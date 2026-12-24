//! Linux desktop integration: processes, opening things, system actions, shortcuts.

use super::{run_ok, run_output, self_exe, spawn_detached, which};
use crate::screens::{self, Screen};
use eframe::egui::{Pos2, Rect, Vec2};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Use X11 (XWayland on Wayland desktops). Set FORGEBAR_WAYLAND=1 to opt out.
pub fn prepare() {
    let has_x = std::env::var_os("DISPLAY").map(|d| !d.is_empty()).unwrap_or(false);
    let opt_out = std::env::var("FORGEBAR_WAYLAND").map(|v| v == "1").unwrap_or(false);
    if has_x && !opt_out {
        // Called first thing in main(), before any thread exists.
        std::env::remove_var("WAYLAND_DISPLAY");
    }
}

/// Open a URL, file or folder with the desktop's default app.
pub fn open(target: &str) -> Result<(), String> {
    if target.starts_with('-') {
        return Err("This link cannot be opened.".into());
    }
    for (prog, pre) in [("xdg-open", vec![]), ("gio", vec!["open".to_string()])] {
        if which(prog).is_some() {
            let mut args = pre.clone();
            args.push(target.to_string());
            return spawn_detached(prog, &args).map_err(|e| e.to_string());
        }
    }
    Err("No program to open links was found (install xdg-utils).".into())
}

/// The connected screens, as X11 (or XWayland) lays them out.
pub fn screens() -> Vec<Screen> {
    list_screens().unwrap_or_default()
}

fn list_screens() -> Option<Vec<Screen>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::ConnectionExt as _;
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let dpi = x11rb::resource_manager::new_from_default(&conn).ok().and_then(|db| db.get_value::<f32>("Xft.dpi", "").ok().flatten());
    let unit = dpi.map(|d| d / 96.0).filter(|u| (0.5..=8.0).contains(u)).unwrap_or(1.0);
    let monitors = conn.randr_get_monitors(root, true).ok()?.reply().ok()?.monitors;
    let mut out = Vec::new();
    for m in monitors.iter().filter(|m| m.width > 0 && m.height > 0) {
        let id = String::from_utf8_lossy(&conn.get_atom_name(m.name).ok()?.reply().ok()?.name).to_string();
        let rect = Rect::from_min_size(Pos2::new(m.x.into(), m.y.into()), Vec2::new(m.width.into(), m.height.into()));
        out.push(Screen { label: id.clone(), id, rect, unit, main: m.primary });
    }
    Some(out)
}

/// The screen the person is working on. Wayland hides the pointer from X11 programs, so
/// KWin is asked instead; on other Wayland desktops this is unknown.
pub fn screen_in_use(screens: &[Screen]) -> Option<usize> {
    let has = |var: &str, part: &str| std::env::var(var).is_ok_and(|v| v.to_ascii_lowercase().contains(part));
    if has("XDG_CURRENT_DESKTOP", "kde") {
        let args = ["--user", "--timeout=1", "call", "org.kde.KWin", "/KWin", "org.kde.KWin", "activeOutputName"];
        let name = run_output("busctl", &args).and_then(|o| o.split('"').nth(1).map(str::to_string));
        if let Some(i) = name.and_then(|n| screens.iter().position(|s| s.id == n)) {
            return Some(i);
        }
    }
    if has("XDG_SESSION_TYPE", "wayland") {
        return None;
    }
    let (x, y) = pointer()?;
    screens::containing(screens, Pos2::new(x.into(), y.into()))
}

fn pointer() -> Option<(i16, i16)> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;
    let (conn, screen) = x11rb::connect(None).ok()?;
    let p = conn.query_pointer(conn.setup().roots.get(screen)?.root).ok()?.reply().ok()?;
    Some((p.root_x, p.root_y))
}

/// Show a file selected in the file manager.
pub fn reveal(path: &Path) -> Result<(), String> {
    // Percent-encoded, so no path can break out of the quoted D-Bus argument.
    let uri = format!("file://{}", path.to_string_lossy().split('/').map(crate::bookmarks::escape).collect::<Vec<_>>().join("/"));
    let ok = run_ok(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.FileManager1",
            "--object-path",
            "/org/freedesktop/FileManager1",
            "--method",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("['{}']", uri.replace('\'', "%27")),
            "",
        ],
    );
    if ok {
        return Ok(());
    }
    let parent = path.parent().unwrap_or(path);
    open(&parent.to_string_lossy())
}

pub fn system_prefers_dark() -> bool {
    if let Some(out) = run_output("gsettings", &["get", "org.gnome.desktop.interface", "color-scheme"]) {
        if out.contains("dark") {
            return true;
        }
        if out.contains("light") || out.contains("default") {
            return false;
        }
    }
    true
}

pub fn notify(title: &str, body: &str) {
    let _ = spawn_detached(
        "notify-send",
        &["-a".into(), crate::APP_NAME.into(), "-i".into(), "forgebar".into(), title.into(), body.into()],
    );
}

/// System power commands (Restart, Shut Down, Sleep, Hibernate).
pub fn power(what: super::Power) -> Result<(), String> {
    let verb = match what {
        super::Power::Restart => "reboot",
        super::Power::Off => "poweroff",
        super::Power::Sleep => "suspend",
        super::Power::Hibernate => "hibernate",
    };
    if run_ok("systemctl", &[verb]) {
        return Ok(());
    }
    if run_ok("loginctl", &[verb]) {
        return Ok(());
    }
    Err(format!("Your system refused \"{verb}\"."))
}

/// Room the system's window buttons take from the top of the settings window.
pub const WINDOW_BUTTONS_H: f32 = 0.0;

/// How long to wait before a lost focus closes the launcher.
pub const LEAVE_DELAY: std::time::Duration = std::time::Duration::ZERO;

/// Whether the system is showing a permission question.
pub fn system_is_asking() -> bool {
    false
}

/// Folders File Search leaves out on this system.
pub fn keep_out_of_index(_: &Path) -> bool {
    false
}

pub const PASTE_HELP: &str = "Press Ctrl+V to paste. Install xdotool (or ydotool) for automatic paste.";

/// Press Ctrl+V in the app that has focus now.
pub fn simulate_paste() -> bool {
    if which("xdotool").is_some() && run_ok("xdotool", &["key", "--clearmodifiers", "ctrl+v"]) {
        return true;
    }
    let on_wayland = std::env::var_os("XDG_SESSION_TYPE").map(|v| v == "wayland").unwrap_or(false);
    if on_wayland && which("wtype").is_some() && run_ok("wtype", &["-M", "ctrl", "v", "-m", "ctrl"]) {
        return true;
    }
    if which("ydotool").is_some() && run_ok("ydotool", &["key", "29:1", "47:1", "47:0", "29:0"]) {
        return true;
    }
    false
}

// ---------- GNOME shortcut, autostart and menu entry ----------

const KEYBINDING_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/forgebar/";

fn parse_gsettings_list(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut inside = false;
    for c in s.chars() {
        if c == '\'' {
            if inside {
                out.push(std::mem::take(&mut cur));
            }
            inside = !inside;
        } else if inside {
            cur.push(c);
        }
    }
    out
}

fn format_gsettings_list(items: &[String]) -> String {
    if items.is_empty() {
        "@as []".into()
    } else {
        format!("[{}]", items.iter().map(|i| format!("'{i}'")).collect::<Vec<_>>().join(", "))
    }
}

pub fn gnome_available() -> bool {
    run_output("gsettings", &["get", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings"]).is_some()
}

pub fn gnome_shortcut_installed() -> bool {
    run_output("gsettings", &["get", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings"])
        .map(|s| parse_gsettings_list(&s).iter().any(|p| p == KEYBINDING_PATH))
        .unwrap_or(false)
}

/// Bind Alt+Space to `forgebar --toggle` in GNOME and free it from the window menu.
pub fn install_gnome_shortcut() -> Result<(), String> {
    let list = run_output("gsettings", &["get", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings"])
        .ok_or("GNOME settings are not available on this desktop.")?;
    let mut items = parse_gsettings_list(&list);
    if !items.iter().any(|p| p == KEYBINDING_PATH) {
        items.push(KEYBINDING_PATH.to_string());
    }
    let schema = format!("org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{KEYBINDING_PATH}");
    // Quoted: GNOME splits the command like a shell, and the path may hold spaces.
    let cmd = format!("\"{}\" --toggle", self_exe());
    let ok = run_ok("gsettings", &["set", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings", &format_gsettings_list(&items)])
        && run_ok("gsettings", &["set", &schema, "name", crate::APP_NAME])
        && run_ok("gsettings", &["set", &schema, "command", &cmd])
        && run_ok("gsettings", &["set", &schema, "binding", "<Alt>space"]);
    if !ok {
        return Err("GNOME did not accept the shortcut.".into());
    }
    // Alt+Space opens the window menu in GNOME by default; give it to ForgeBar.
    let wm = run_output("gsettings", &["get", "org.gnome.desktop.wm.keybindings", "activate-window-menu"]).unwrap_or_default();
    let remaining: Vec<String> = parse_gsettings_list(&wm).into_iter().filter(|b| b.to_lowercase() != "<alt>space").collect();
    let _ = run_ok("gsettings", &["set", "org.gnome.desktop.wm.keybindings", "activate-window-menu", &format_gsettings_list(&remaining)]);
    Ok(())
}

pub fn remove_gnome_shortcut() -> Result<(), String> {
    let list = run_output("gsettings", &["get", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings"])
        .ok_or("GNOME settings are not available on this desktop.")?;
    let items: Vec<String> = parse_gsettings_list(&list).into_iter().filter(|p| p != KEYBINDING_PATH).collect();
    run_ok("gsettings", &["set", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings", &format_gsettings_list(&items)]);
    Ok(())
}

fn autostart_file() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::store::home_dir().join(".config"));
    base.join("autostart").join("forgebar.desktop")
}

pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
    let file = autostart_file();
    if enabled {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nComment=Open, find and calculate from the keyboard\nExec=\"{exe}\" --daemon\nIcon=forgebar\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            name = crate::APP_NAME,
            exe = self_exe()
        );
        std::fs::write(&file, text).map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(&file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

pub fn launch_at_login_enabled() -> bool {
    autostart_file().exists()
}

/// Put ForgeBar in the app menu with its own icon.
pub fn install_menu_entry() -> Result<PathBuf, String> {
    let share = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::store::home_dir().join(".local/share"));
    let icon_dir = share.join("icons/hicolor/256x256/apps");
    std::fs::create_dir_all(&icon_dir).map_err(|e| e.to_string())?;
    crate::logo::save_png(&icon_dir.join("forgebar.png"), 256)?;
    let app_dir = share.join("applications");
    std::fs::create_dir_all(&app_dir).map_err(|e| e.to_string())?;
    let file = app_dir.join("forgebar.desktop");
    let text = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nGenericName=Launcher\nComment=Open, find and calculate from the keyboard\nExec=\"{exe}\" --toggle\nIcon=forgebar\nTerminal=false\nCategories=Utility;\nKeywords=launcher;search;clipboard;calculator;snippets;\nStartupWMClass=forgebar\nActions=Settings;\n\n[Desktop Action Settings]\nName={name} Settings\nExec=\"{exe}\" --settings\n",
        name = crate::APP_NAME,
        exe = self_exe()
    );
    std::fs::write(&file, text).map_err(|e| e.to_string())?;
    let _ = run_ok("update-desktop-database", &[&app_dir.to_string_lossy()]);
    Ok(file)
}

/// (title, panel id, icon, keywords): pages of GNOME Settings.
pub fn settings_panels() -> Vec<(&'static str, &'static str, &'static str, &'static [&'static str])> {
    vec![
        ("Wi-Fi", "wifi", "wifi", &["wireless", "network"]),
        ("Network", "network", "network", &["ethernet", "vpn", "proxy"]),
        ("Bluetooth", "bluetooth", "bluetooth", &["devices"]),
        ("Displays", "display", "monitor", &["monitor", "screen", "resolution", "night light"]),
        ("Sound", "sound", "volume-2", &["audio", "volume", "speaker", "microphone"]),
        ("Power", "power", "battery-charging", &["battery", "sleep", "suspend"]),
        ("Multitasking", "multitasking", "layers", &["workspaces", "hot corner"]),
        ("Appearance", "background", "palette", &["wallpaper", "dark mode", "theme"]),
        ("Apps", "applications", "app-window", &["permissions", "default apps"]),
        ("Notifications", "notifications", "bell", &["do not disturb"]),
        ("Search", "search", "search", &[]),
        ("Online Accounts", "online-accounts", "globe", &["google", "nextcloud"]),
        ("Sharing", "sharing", "share-2", &["remote desktop", "file sharing"]),
        ("Mouse & Touchpad", "mouse", "mouse", &["pointer", "scroll"]),
        ("Keyboard", "keyboard", "keyboard", &["shortcuts", "input sources", "layout"]),
        ("Color", "color", "pipette", &["calibration"]),
        ("Printers", "printers", "printer", &["printing"]),
        ("Accessibility", "universal-access", "accessibility", &["zoom", "screen reader", "contrast"]),
        ("Privacy & Security", "privacy", "shield", &["location", "camera", "screen lock"]),
        ("System", "system", "settings", &["about", "users", "date", "time", "region", "language"]),
        ("Date & Time", "datetime", "clock", &["clock", "time zone"]),
        ("Users", "users", "user", &["accounts", "password"]),
        ("Region & Language", "region", "languages", &["locale", "formats"]),
        ("Wacom Tablet", "wacom", "pen", &["pen", "stylus"]),
    ]
}

pub fn open_settings_panel(panel: &str) -> Result<(), String> {
    if which("gnome-control-center").is_some() {
        return spawn_detached("gnome-control-center", &[panel.to_string()]).map_err(|e| e.to_string());
    }
    if which("systemsettings").is_some() {
        return spawn_detached("systemsettings", &[]).map_err(|e| e.to_string());
    }
    if which("xfce4-settings-manager").is_some() {
        return spawn_detached("xfce4-settings-manager", &[]).map_err(|e| e.to_string());
    }
    Err("No system settings app was found.".into())
}

pub fn icon_theme() -> Option<String> {
    run_output("gsettings", &["get", "org.gnome.desktop.interface", "icon-theme"])
        .map(|s| s.trim().trim_matches('\'').to_string())
        .filter(|s| !s.is_empty())
}


pub fn icon_roots() -> Vec<PathBuf> {
    let home = crate::store::home_dir();
    let mut roots = vec![home.join(".local/share/icons"), home.join(".icons")];
    roots.extend(super::apps::data_dirs().into_iter().map(|d| d.join("icons")));
    roots
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| crate::store::home_dir().join(fallback))
}

pub fn data_base() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}

pub fn config_base() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

pub fn cache_base() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache")
}

/// The per-user runtime folder systemd creates with mode 0700.
pub fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_dir())
}

pub fn trash(p: &Path) -> bool {
    run_ok("gio", &["trash", &p.to_string_lossy()])
}

/// Password managers mark copied secrets with an extra clipboard format.
/// True when the current clipboard carries that mark.
pub fn clipboard_is_secret() -> bool {
    secret_mark().unwrap_or(false)
}

fn secret_mark() -> Option<bool> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, CreateWindowAux, WindowClass};
    use x11rb::protocol::Event;
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let atom = |name: &[u8]| conn.intern_atom(false, name).ok()?.reply().ok().map(|r| r.atom);
    let (clipboard, targets, hint, slot) = (atom(b"CLIPBOARD")?, atom(b"TARGETS")?, atom(b"x-kde-passwordManagerHint")?, atom(b"FORGEBAR_TARGETS")?);
    let win = conn.generate_id().ok()?;
    conn.create_window(0, win, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new()).ok()?;
    conn.convert_selection(win, clipboard, targets, slot, x11rb::CURRENT_TIME).ok()?;
    conn.flush().ok()?;
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        match conn.poll_for_event().ok()? {
            Some(Event::SelectionNotify(e)) => {
                if e.property == x11rb::NONE {
                    return Some(false);
                }
                let reply = conn.get_property(true, win, slot, AtomEnum::ATOM, 0, 1024).ok()?.reply().ok()?;
                let found = reply.value32()?.any(|a| a == hint);
                return Some(found);
            }
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    None
}

/// Call `on_press` for every Alt+Space (X11). Returns only when listening is impossible,
/// for example because another program already owns the keys.
pub fn listen_alt_space(on_press: impl FnMut()) -> Result<(), String> {
    grab_alt_space(on_press).map_err(|e| e.to_string())
}

fn grab_alt_space(mut on_press: impl FnMut()) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};
    use x11rb::protocol::Event;
    const SPACE: u32 = 0x20;
    let (conn, screen) = x11rb::connect(None)?;
    let setup = conn.setup();
    let root = setup.roots.get(screen).ok_or("no X11 screen")?.root;
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let map = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let per_key = usize::from(map.keysyms_per_keycode).max(1);
    let row = map.keysyms.chunks(per_key).position(|k| k.first() == Some(&SPACE)).ok_or("the keyboard has no Space key")?;
    let code = min + u8::try_from(row)?;
    // Caps Lock and Num Lock count as modifiers, so grab every mix of them.
    for locks in [ModMask::default(), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
        // `check` turns "already taken" into an error here instead of ending the process.
        conn.grab_key(false, root, ModMask::M1 | locks, code, GrabMode::ASYNC, GrabMode::ASYNC)?.check().map_err(|_| "another program already uses these keys")?;
    }
    loop {
        if let Event::KeyPress(_) = conn.wait_for_event()? {
            on_press();
        }
    }
}
