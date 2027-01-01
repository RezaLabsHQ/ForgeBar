//! Shortcuts that work everywhere on Linux. KDE and GNOME keep the keyboard to themselves
//! under Wayland, so each is asked in its own way; any other desktop goes through X11.

use super::{run_ok, run_output, self_exe};
use crate::hotkey::{Combo, Report, OPEN};
use crate::keys::{Order, Wanted};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// Called with the item whose keys were pressed.
type Pressed = Arc<dyn Fn(&str) + Send + Sync>;

pub fn desktop_is(name: &str) -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_ascii_lowercase().contains(name))
}

/// Carry out orders as long as they come. Runs on its own thread.
pub fn listen_for_keys(orders: mpsc::Receiver<Order>, pressed: Pressed) {
    let mut kde = desktop_is("kde").then(|| Kde::connect(pressed.clone())).flatten();
    let gnome = kde.is_none() && desktop_is("gnome") && gnome_available();
    let mut x11 = None;
    while let Ok(order) = orders.recv() {
        let report = match &mut kde {
            Some(kde) => kde.apply(&order.wanted),
            None if gnome => gnome_apply(&order.wanted, order.chosen),
            None => match x11.get_or_insert_with(|| X11::start(pressed.clone())) {
                Ok(x) => x.apply(&order.wanted),
                Err(e) => Report { note: format!("ForgeBar cannot listen for keys here: {e}"), ..Report::default() },
            },
        };
        let _ = order.reply.send(report);
    }
}

fn taken_by(who: &str) -> String {
    format!("{who} already uses these keys")
}

// ---------------------------------------------------------------- KDE

mod kde {
    pub const BUS: &str = "org.kde.kglobalaccel";
    pub const PATH: &str = "/kglobalaccel";
    pub const ACCEL: &str = "org.kde.KGlobalAccel";
    /// KDE files our keys under this name.
    pub const COMPONENT: &str = "forgebar";
    pub const COMPONENT_PATH: &str = "/component/forgebar";
    pub const COMPONENT_IFACE: &str = "org.kde.kglobalaccel.Component";
    /// The app menu entry, which people can give keys in KDE's own settings.
    pub const MENU_ENTRY: &str = "forgebar.desktop";
    /// The keys work now, and come from us and not from what KDE remembers.
    pub const PRESENT_AS_GIVEN: u32 = 2 | 4;
}

/// Four keys, of which shortcuts here use one. This is how Qt sends a key sequence.
type Sequence = (Vec<i32>,);
/// Name, readable name, the same for its program and context, its keys and default keys.
type Owner = (String, String, String, String, String, String, Vec<i32>, Vec<i32>);

fn sequence(combo: Combo) -> Sequence {
    (vec![combo.qt(), 0, 0, 0],)
}

struct Kde {
    bus: zbus::blocking::Connection,
    last: Arc<Mutex<Vec<Wanted>>>,
}

impl Kde {
    fn connect(pressed: Pressed) -> Option<Kde> {
        let bus = zbus::blocking::connection::Builder::session().ok()?.method_timeout(Duration::from_secs(2)).build().ok()?;
        let kde = Kde { bus, last: Arc::default() };
        kde.call::<_, Vec<Vec<String>>>("allMainComponents", &()).ok()?;
        let component = zbus::blocking::Proxy::new(&kde.bus, kde::BUS, kde::COMPONENT_PATH, kde::COMPONENT_IFACE).ok()?;
        let presses = component.receive_signal("globalShortcutPressed").ok()?;
        std::thread::spawn(move || {
            for signal in presses {
                if let Ok((component, item, _time)) = signal.body().deserialize::<(String, String, i64)>() {
                    if component == kde::COMPONENT {
                        pressed(&item);
                    }
                }
            }
        });
        // KDE forgets who is listening when its window manager starts again.
        let (bus, last) = (kde.bus.clone(), kde.last.clone());
        std::thread::spawn(move || {
            let Ok(accel) = zbus::blocking::Proxy::new(&bus, kde::BUS, kde::PATH, kde::ACCEL) else { return };
            let Ok(owners) = accel.receive_owner_changed() else { return };
            for _ in owners.flatten() {
                let wanted = last.lock().map(|l| l.clone()).unwrap_or_default();
                Kde { bus: bus.clone(), last: last.clone() }.apply(&wanted);
            }
        });
        Some(kde)
    }

    fn call<B, R>(&self, method: &str, body: &B) -> zbus::Result<R>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
        R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    {
        self.bus.call_method(Some(kde::BUS), kde::PATH, Some(kde::ACCEL), method, body)?.body().deserialize()
    }

    /// Take back everything KDE has from us, also what an earlier run left behind.
    fn clear(&self) {
        let ours = self.bus.call_method(Some(kde::BUS), kde::COMPONENT_PATH, Some(kde::COMPONENT_IFACE), "shortcutNames", &());
        let ours: Vec<String> = ours.and_then(|r| r.body().deserialize()).unwrap_or_default();
        for item in ours {
            let _ = self.call::<_, bool>("unregister", &(kde::COMPONENT, item.as_str()));
        }
    }

    fn apply(&mut self, wanted: &[Wanted]) -> Report {
        self.clear();
        let mut report = Report::default();
        for w in wanted {
            if let Err(why) = self.register(w) {
                match why {
                    Refused::Ours if w.item == OPEN => {}
                    Refused::Ours => drop(report.problems.insert(w.item.clone(), taken_by("ForgeBar's own entry in KDE's shortcuts"))),
                    Refused::By(owner) => drop(report.problems.insert(w.item.clone(), taken_by(&owner))),
                    Refused::Error(e) => drop(report.problems.insert(w.item.clone(), format!("KDE did not accept it: {e}"))),
                }
            }
        }
        if let Ok(mut last) = self.last.lock() {
            *last = wanted.to_vec();
        }
        let same = |keys: &i32| wanted.iter().any(|w| w.item == OPEN && w.combo.qt() == *keys);
        if self.menu_entry_keys().is_some_and(|keys| !same(&keys)) {
            report.note = "KDE also opens ForgeBar with the keys you gave it in System Settings > Shortcuts. Change those there.".into();
        }
        report
    }

    fn register(&self, w: &Wanted) -> Result<(), Refused> {
        let id = [kde::COMPONENT, w.item.as_str(), crate::APP_NAME, w.name.as_str()];
        let error = |e: zbus::Error| Refused::Error(e.to_string());
        let keys = sequence(w.combo);
        // KDE may give the same keys to two programs, and then both act on them.
        let owners: Vec<Owner> = self.call("globalShortcutsByKey", &(keys.clone(), (0i32,))).map_err(error)?;
        match owners.into_iter().find(|o| o.2 != kde::COMPONENT) {
            Some(o) if o.2 == kde::MENU_ENTRY => return Err(Refused::Ours),
            Some(o) => return Err(Refused::By(if o.1.is_empty() || o.1 == o.3 { o.3 } else { format!("{} ({})", o.3, o.1) })),
            None => {}
        }
        self.bus.call_method(Some(kde::BUS), kde::PATH, Some(kde::ACCEL), "doRegister", &(&id[..],)).map_err(error)?;
        let given: Vec<Sequence> = self.call("setShortcutKeys", &(&id[..], vec![keys.clone()], kde::PRESENT_AS_GIVEN)).map_err(error)?;
        if given.iter().any(|(k,)| k.first() == keys.0.first()) {
            return Ok(());
        }
        let _ = self.call::<_, bool>("unregister", &(kde::COMPONENT, w.item.as_str()));
        Err(Refused::By("Another program".into()))
    }

    /// The keys KDE itself opens ForgeBar with, if any.
    fn menu_entry_keys(&self) -> Option<i32> {
        let id = [kde::MENU_ENTRY, "_launch", "", ""];
        let keys: Vec<Sequence> = self.call("shortcutKeys", &(&id[..],)).ok()?;
        keys.first()?.0.first().copied().filter(|k| *k != 0)
    }
}

/// Why KDE did not give us the keys.
enum Refused {
    /// They already open ForgeBar.
    Ours,
    By(String),
    Error(String),
}

// ---------------------------------------------------------------- GNOME

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const GNOME_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/forgebar";
const WINDOW_MENU: [&str; 2] = ["org.gnome.desktop.wm.keybindings", "activate-window-menu"];

fn gnome_available() -> bool {
    run_output("gsettings", &["get", MEDIA_KEYS, "custom-keybindings"]).is_some()
}

fn parse_list(s: &str) -> Vec<String> {
    // Every other piece between quotes is an entry.
    s.split('\'').skip(1).step_by(2).map(str::to_string).collect()
}

fn format_list(items: &[String]) -> String {
    if items.is_empty() {
        "@as []".into()
    } else {
        format!("[{}]", items.iter().map(|i| format!("'{i}'")).collect::<Vec<_>>().join(", "))
    }
}

/// One value the way `gsettings` reads and writes it.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// The command GNOME runs. It splits it like a shell, so file names are quoted for that.
fn gnome_command(program: &str, item: &str) -> String {
    let word = |w: &str| format!("'{}'", w.replace('\'', "'\\''"));
    if item == OPEN {
        format!("{} --toggle", word(program))
    } else {
        format!("{} --run {}", word(program), word(item))
    }
}

/// A binding as a set, so "<Primary><Alt>a" and "<Alt><Ctrl>A" are the same.
fn parts(binding: &str) -> Vec<String> {
    let lower = binding.to_lowercase();
    let mut parts: Vec<String> = lower.split(['<', '>']).filter(|p| !p.is_empty()).map(|p| match p {
        "primary" | "ctrl" => "control".into(),
        "mod1" => "alt".into(),
        "mod4" => "super".into(),
        other => other.into(),
    }).collect();
    parts.sort();
    parts
}

/// What GNOME itself does with these keys, from `gsettings list-recursively` lines such as
/// "org.gnome.desktop.wm.keybindings close ['<Alt>F4']".
fn gnome_use(listed: &str, binding: &str) -> Option<String> {
    let wanted = parts(binding);
    listed.lines().find_map(|line| {
        let mut words = line.splitn(3, ' ');
        let (schema, name, value) = (words.next()?, words.next()?, words.next()?);
        let freed = [schema, name] == WINDOW_MENU;
        (!freed && parse_list(value).iter().any(|b| parts(b) == wanted)).then(|| name.replace('-', " "))
    })
}

/// GNOME runs a command of ours for each shortcut. That changes the person's GNOME settings,
/// so it only happens when they `chose` something just now.
fn gnome_apply(wanted: &[Wanted], chosen: bool) -> Report {
    let list = parse_list(&run_output("gsettings", &["get", MEDIA_KEYS, "custom-keybindings"]).unwrap_or_default());
    let (ours, theirs): (Vec<String>, Vec<String>) = list.iter().cloned().partition(|p| p.starts_with(GNOME_PATH));
    let program = self_exe();
    let schema = |path: &str| format!("{MEDIA_KEYS}.custom-keybinding:{path}");
    let plan: Vec<(String, [(&str, String); 3])> = wanted
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let path = if w.item == OPEN { format!("{GNOME_PATH}/") } else { format!("{GNOME_PATH}-{i}/") };
            (path, [("name", quoted(&format!("ForgeBar: {}", w.name))), ("command", quoted(&gnome_command(&program, &w.item))), ("binding", quoted(&w.combo.gnome()))])
        })
        .collect();
    let value = |path: &str, key: &str| run_output("gsettings", &["get", &schema(path), key]).unwrap_or_default();
    let same = plan.len() == ours.len() && plan.iter().all(|(path, values)| ours.contains(path) && parts(value(path, "binding").trim().trim_matches('\'')) == parts(values[2].1.trim_matches('\'')));

    let note = "GNOME listens for these keys itself and opens ForgeBar. Alt+Space replaces GNOME's own window menu.";
    let mut report = Report { note: note.into(), needs_setup: !same, ..Report::default() };
    if !chosen {
        return report;
    }
    let mut ok = true;
    for (path, values) in &plan {
        for (key, value) in values {
            ok &= run_ok("gsettings", &["set", &schema(path), key, value]);
        }
    }
    let all: Vec<String> = theirs.into_iter().chain(plan.iter().map(|(path, _)| path.clone())).collect();
    ok &= run_ok("gsettings", &["set", MEDIA_KEYS, "custom-keybindings", &format_list(&all)]);
    for path in ours.iter().filter(|p| !plan.iter().any(|(path, _)| path == *p)) {
        let _ = run_ok("gsettings", &["reset-recursively", &schema(path)]);
    }
    share_window_menu(wanted);
    if !ok {
        report.note = "GNOME did not accept the shortcuts.".into();
        return report;
    }
    report.needs_setup = false;
    let listed: String = ["org.gnome.desktop.wm.keybindings", "org.gnome.shell.keybindings", "org.gnome.mutter.keybindings", "org.gnome.mutter.wayland.keybindings", MEDIA_KEYS]
        .iter()
        .filter_map(|schema| run_output("gsettings", &["list-recursively", schema]))
        .collect();
    for w in wanted {
        if let Some(name) = gnome_use(&listed, &w.combo.gnome()) {
            report.problems.insert(w.item.clone(), taken_by(&format!("GNOME (\"{name}\")")));
        }
    }
    report
}

/// Alt+Space opens the window menu in GNOME. Take it while we use it, and give it back after.
fn share_window_menu(wanted: &[Wanted]) {
    const KEYS: &str = "<Alt>space";
    let [schema, name] = WINDOW_MENU;
    let now = parse_list(&run_output("gsettings", &["get", schema, name]).unwrap_or_default());
    let we_use_it = wanted.iter().any(|w| parts(&w.combo.gnome()) == parts(KEYS));
    if we_use_it && now.iter().any(|b| parts(b) == parts(KEYS)) {
        let rest: Vec<String> = now.into_iter().filter(|b| parts(b) != parts(KEYS)).collect();
        let _ = run_ok("gsettings", &["set", schema, name, &format_list(&rest)]);
    } else if !we_use_it && now.is_empty() {
        let _ = run_ok("gsettings", &["reset", schema, name]);
    }
}

// ---------------------------------------------------------------- X11

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, Mapping, ModMask};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

/// Caps Lock and Num Lock count as modifiers, so every mix of them is grabbed.
const LOCKS: [u16; 4] = [0, 2, 16, 2 | 16];
/// Shift, Control, Alt and Super.
const HELD: u16 = 1 | 4 | 8 | 64;

/// The keys grabbed now: modifiers, key code, item.
type Grabs = Vec<(u16, u8, String)>;

struct X11 {
    conn: RustConnection,
    root: u32,
    wanted: Mutex<Vec<Wanted>>,
    grabs: Mutex<Grabs>,
}

fn x11_modifiers(c: Combo) -> u16 {
    [(c.shift, 1), (c.ctrl, 4), (c.alt, 8), (c.system, 64)].iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum()
}

impl X11 {
    fn start(pressed: Pressed) -> Result<Arc<X11>, String> {
        let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let root = conn.setup().roots.get(screen).ok_or("no screen")?.root;
        let x = Arc::new(X11 { conn, root, wanted: Mutex::default(), grabs: Mutex::default() });
        let listener = x.clone();
        std::thread::spawn(move || {
            while let Ok(event) = listener.conn.wait_for_event() {
                match event {
                    Event::KeyPress(e) => {
                        let held = u16::from(e.state) & HELD;
                        let item = listener.grabs.lock().ok().and_then(|g| g.iter().find(|(m, code, _)| (*m, *code) == (held, e.detail)).map(|(_, _, item)| item.clone()));
                        if let Some(item) = item {
                            pressed(&item);
                        }
                    }
                    // Another keyboard layout moves the keys.
                    Event::MappingNotify(e) if e.request != Mapping::POINTER => {
                        let wanted = listener.wanted.lock().map(|w| w.clone()).unwrap_or_default();
                        listener.apply(&wanted);
                    }
                    _ => {}
                }
            }
        });
        Ok(x)
    }

    /// The code of the key that types `keysym`, also when it needs Shift for that.
    fn code(&self, keysym: u32) -> Option<u8> {
        let (min, max) = (self.conn.setup().min_keycode, self.conn.setup().max_keycode);
        let map = self.conn.get_keyboard_mapping(min, max - min + 1).ok()?.reply().ok()?;
        let per_key = usize::from(map.keysyms_per_keycode).max(1);
        let row = (0..per_key.min(2)).find_map(|column| map.keysyms.chunks(per_key).position(|k| k.get(column) == Some(&keysym)))?;
        min.checked_add(u8::try_from(row).ok()?)
    }

    fn apply(&self, wanted: &[Wanted]) -> Report {
        let (Ok(mut grabs), Ok(mut last)) = (self.grabs.lock(), self.wanted.lock()) else { return Report::default() };
        *last = wanted.to_vec();
        for (held, code, _) in grabs.drain(..) {
            for locks in LOCKS {
                let _ = self.conn.ungrab_key(code, self.root, ModMask::from(held | locks));
            }
        }
        let mut report = Report::default();
        for w in wanted {
            let held = x11_modifiers(w.combo);
            let Some(code) = self.code(w.combo.keysym()) else {
                report.problems.insert(w.item.clone(), "Your keyboard has no such key".into());
                continue;
            };
            // `check` turns "already taken" into an answer instead of ending the connection.
            let grab = |locks: u16| self.conn.grab_key(false, self.root, ModMask::from(held | locks), code, GrabMode::ASYNC, GrabMode::ASYNC).is_ok_and(|c| c.check().is_ok());
            if LOCKS.into_iter().all(grab) {
                grabs.push((held, code, w.item.clone()));
            } else {
                report.problems.insert(w.item.clone(), taken_by("Another program"));
            }
        }
        let _ = self.conn.flush();
        if std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") {
            report.note = "Your desktop keeps keys to itself under Wayland, so these only work while some windows are in front. In your desktop's keyboard settings, bind \"forgebar --toggle\" to open ForgeBar, or \"forgebar --run\" and an item such as app:firefox.desktop.".into();
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_lists_go_in_and_out() {
        let list = vec!["/a/".to_string(), "/b/".to_string()];
        assert_eq!(parse_list(&format_list(&list)), list);
        assert_eq!((parse_list("@as []"), format_list(&[])), (Vec::new(), "@as []".to_string()));
    }

    #[test]
    fn gnome_commands_keep_odd_file_names_whole() {
        assert_eq!(gnome_command("/opt/my apps/forgebar", OPEN), "'/opt/my apps/forgebar' --toggle");
        let command = gnome_command("/bin/echo", "file:/a b/it's $(here); \"x\"\\y");
        // A shell splits it the way GNOME does.
        let out = std::process::Command::new("sh").args(["-c", &command]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end(), "--run file:/a b/it's $(here); \"x\"\\y");
        assert_eq!(quoted("it's \\"), "'it\\'s \\\\'");
    }

    #[test]
    fn gnome_bindings_are_compared_by_meaning() {
        assert_eq!(parts("<Primary><Alt>Left"), parts("<Alt><Control>left"));
        assert_ne!(parts("<Alt>a"), parts("<Alt><Shift>a"));
        let listed = "org.gnome.desktop.wm.keybindings activate-window-menu ['<Alt>space']\norg.gnome.desktop.wm.keybindings switch-to-workspace-left ['<Super>Page_Up', '<Ctrl><Alt>Left']";
        assert_eq!(gnome_use(listed, "<Control><Alt>Left").as_deref(), Some("switch to workspace left"));
        assert_eq!(gnome_use(listed, "<Alt>space"), None, "ForgeBar takes this one over");
    }
}
