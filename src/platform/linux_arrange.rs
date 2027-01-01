//! Other programs' windows on Linux. KDE does the moving itself, through small scripts I
//! hand to its window manager; X11 window managers take standard messages. Wayland gives
//! programs no say over windows, so other Wayland desktops cannot do this.

use super::{keys::desktop_is, screens};
use crate::arrange::{Drag, Mover, News, Support, Tell, Window};
use crate::drags::{self, Eyes, Hand};
use crate::zones::Area;
use eframe::egui::{Pos2, Rect, Vec2};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, KeyButMask, Window as XWindow};
use x11rb::rust_connection::RustConnection;

fn env_is(name: &str, value: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.eq_ignore_ascii_case(value))
}

/// Scripts for Plasma 5 would have to be written in other words.
fn has_plasma() -> bool {
    desktop_is("kde") && env_is("KDE_SESSION_VERSION", "6")
}

pub fn arranging() -> Support {
    if has_plasma() {
        Support::Full
    } else if env_is("XDG_SESSION_TYPE", "wayland") {
        Support::Nothing("This desktop does not let other programs move windows under Wayland. It works on KDE Plasma 6, and in X11 sessions.")
    } else if has_compositor().unwrap_or(false) {
        Support::Full
    } else {
        Support::NoBar("The places at the top need a desktop that can draw see-through windows. Turn on window effects or a compositor for them.")
    }
}

/// No desktop here asks for a permission.
pub fn allow_arranging() {}

pub fn window_mover(tell: Tell) -> Result<Box<dyn Mover>, String> {
    if has_plasma() {
        return Ok(Box::new(Kwin::connect(tell)?));
    }
    match arranging() {
        Support::Nothing(why) => Err(why.into()),
        support => Ok(Box::new(X11Mover { x: X11Windows::connect()?, bar: support == Support::Full, on: Arc::default(), tell })),
    }
}

// ---------------------------------------------------------------- KDE

const KWIN: &str = "org.kde.KWin";
const SCRIPTING: &str = "org.kde.kwin.Scripting";
const OUR_PATH: &str = "/ForgeBar";
/// KWin answers in a few milliseconds.
const PATIENCE: Duration = Duration::from_millis(1500);

/// What every script starts with.
const WORDS: &str = r#"
function say(what) { callDBus("@BUS@", "/ForgeBar", "com.rezalabshq.ForgeBar", "Tell", JSON.stringify(what)); }
function box(r) { return [r.x, r.y, r.width, r.height]; }
function ours(w) { return w.resourceClass == "forgebar" && w.caption != "ForgeBar Settings"; }
function movable(w) { return w.moveable && !w.fullScreen && !ours(w); }
"#;

/// The window being worked in. While the launcher is open, that is the one below it.
const FRONT: &str = r#"
var w = workspace.activeWindow;
if (w && ours(w)) {
    var here = workspace.stackingOrder.filter(function (o) { return o.normalWindow && !ours(o) && !o.minimized && (o.onAllDesktops || o.desktops.indexOf(workspace.currentDesktop) >= 0); });
    w = here[here.length - 1];
}
say({ turn: @TURN@, window: w && w.normalWindow ? { id: String(w.internalId), frame: box(w.frameGeometry), full: w.fullScreen } : null });
"#;

const AREAS: &str = r#"
say({ turn: @TURN@, areas: workspace.screens.map(function (s) {
    return { id: s.name, screen: box(s.geometry), work: box(workspace.clientArea(KWin.MaximizeArea, s, workspace.currentDesktop)) };
}) });
"#;

const PUT: &str = r#"
var w = workspace.stackingOrder.filter(function (o) { return String(o.internalId) == "@ID@"; })[0];
if (!w) { say({ turn: @TURN@, problem: "The window is gone." }); }
else if (!movable(w)) { say({ turn: @TURN@, problem: "This window cannot be moved." }); }
else {
    w.setMaximize(false, false);
    if (w.tile) { w.tile = null; }
    var size = w.resizeable ? [@W@, @H@] : [w.frameGeometry.width, w.frameGeometry.height];
    w.frameGeometry = { x: @X@, y: @Y@, width: size[0], height: size[1] };
    say({ turn: @TURN@ });
}
"#;

/// Stays loaded while the bar is switched on. The timer keeps a fast mouse from flooding the
/// bus, and still sends the last position.
const DRAGS: &str = r#"
var moving = null;
var timer = new QTimer();
timer.singleShot = true;
timer.interval = 16;
function at() { return [workspace.cursorPos.x, workspace.cursorPos.y]; }
timer.timeout.connect(function () { if (moving) { say({ moving: at() }); } });
function follow(w) {
    w.interactiveMoveResizeStarted.connect(function () {
        moving = w.move && movable(w) ? { id: String(w.internalId), from: box(w.frameGeometry) } : null;
    });
    w.interactiveMoveResizeStepped.connect(function () { if (moving && !timer.active) { timer.start(); } });
    w.interactiveMoveResizeFinished.connect(function () {
        if (!moving) { return; }
        say({ dropped: at(), window: { id: moving.id, frame: moving.from }, now: box(w.frameGeometry) });
        moving = null;
    });
}
workspace.stackingOrder.forEach(follow);
workspace.windowAdded.connect(follow);
"#;

/// The name the script above goes by.
const DRAGS_NAME: &str = "forgebar-drags";

type Box4 = [f32; 4];

fn rect([x, y, w, h]: Box4) -> Rect {
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h))
}

#[derive(Deserialize, Debug)]
struct SaidWindow {
    id: String,
    frame: Box4,
    #[serde(default)]
    full: bool,
}

#[derive(Deserialize, Debug)]
struct SaidArea {
    id: String,
    screen: Box4,
    work: Box4,
}

/// Anything a script says.
#[derive(Deserialize, Debug, Default)]
#[serde(default)]
struct Said {
    /// Which question this answers.
    turn: u64,
    problem: String,
    window: Option<SaidWindow>,
    areas: Vec<SaidArea>,
    moving: Option<[f32; 2]>,
    dropped: Option<[f32; 2]>,
    now: Box4,
}

impl Said {
    /// What this says about a drag, if anything.
    fn drag(&self) -> Option<Drag> {
        if let Some([x, y]) = self.moving {
            return Some(Drag::Moving(Pos2::new(x, y)));
        }
        let ([x, y], window) = (self.dropped?, self.window.as_ref()?);
        // Escape puts the window back where it was.
        let back = rect(self.now).min.distance(rect(window.frame).min) < 1.0;
        Some(if back { Drag::Ended } else { Drag::Dropped { window: Window { id: window.id.clone(), frame: rect(window.frame) }, at: Pos2::new(x, y) } })
    }
}

/// Listens to the scripts. Anyone on the bus can call it, so only KWin is believed.
struct Ear {
    kwin: Arc<Mutex<String>>,
    answers: mpsc::Sender<Said>,
    tell: Tell,
}

#[zbus::interface(name = "com.rezalabshq.ForgeBar")]
impl Ear {
    fn tell(&self, #[zbus(header)] header: zbus::message::Header<'_>, text: &str) {
        let from = header.sender().map(|s| s.as_str());
        if from.is_none() || self.kwin.lock().map_or(true, |kwin| from != Some(kwin.as_str())) {
            return;
        }
        let Ok(said) = serde_json::from_str::<Said>(text) else { return };
        match said.drag() {
            Some(drag) => (self.tell)(News::Drag(drag)),
            None => drop(self.answers.send(said)),
        }
    }
}

struct Kwin {
    bus: zbus::blocking::Connection,
    answers: mpsc::Receiver<Said>,
    turn: u64,
}

impl Kwin {
    fn connect(tell: Tell) -> Result<Kwin, String> {
        let text = |e: zbus::Error| format!("KDE does not answer: {e}");
        let bus = zbus::blocking::connection::Builder::session().map_err(text)?.method_timeout(Duration::from_secs(2)).build().map_err(text)?;
        let owner = |bus: &zbus::blocking::Connection| -> zbus::Result<String> { bus.call_method(Some("org.freedesktop.DBus"), "/", Some("org.freedesktop.DBus"), "GetNameOwner", &(KWIN,))?.body().deserialize() };
        let kwin = Arc::new(Mutex::new(owner(&bus).map_err(text)?));
        let (send, answers) = mpsc::channel();
        bus.object_server().at(OUR_PATH, Ear { kwin: kwin.clone(), answers: send, tell: tell.clone() }).map_err(text)?;
        let watch = bus.clone();
        std::thread::spawn(move || {
            let Ok(proxy) = zbus::blocking::Proxy::new(&watch, KWIN, "/Scripting", SCRIPTING) else { return };
            let Ok(owners) = proxy.receive_owner_changed() else { return };
            for new in owners.flatten() {
                let changed = kwin.lock().is_ok_and(|mut now| std::mem::replace(&mut *now, new.to_string()) != new.as_str());
                if changed {
                    tell(News::Restarted);
                }
            }
        });
        Ok(Kwin { bus, answers, turn: 0 })
    }

    fn script(name: &str) -> PathBuf {
        super::runtime_dir().unwrap_or_else(crate::store::cache_dir).join(format!("{name}.js"))
    }

    fn unload(&self, name: &str) {
        let _ = self.bus.call_method(Some(KWIN), "/Scripting", Some(SCRIPTING), "unloadScript", &(name,));
    }

    fn load(&self, name: &str, body: &str) -> Result<(), String> {
        let text = |e: zbus::Error| format!("KDE did not take the request: {e}");
        let me = self.bus.unique_name().map(|n| n.to_string()).unwrap_or_default();
        let path = Kwin::script(name);
        crate::store::write_private(&path, format!("{}{body}", WORDS.replace("@BUS@", &me)).as_bytes()).map_err(|e| e.to_string())?;
        self.unload(name);
        let id: i32 = self.bus.call_method(Some(KWIN), "/Scripting", Some(SCRIPTING), "loadScript", &(path.to_string_lossy().as_ref(), name)).and_then(|r| r.body().deserialize()).map_err(text)?;
        if id < 0 {
            return Err("KDE did not take the request.".into());
        }
        self.bus.call_method(Some(KWIN), format!("/Scripting/Script{id}"), Some("org.kde.kwin.Script"), "run", &()).map_err(text)?;
        Ok(())
    }

    /// Run a script once and wait for its answer.
    fn ask(&mut self, body: &str) -> Result<Said, String> {
        const NAME: &str = "forgebar-ask";
        self.turn += 1;
        self.load(NAME, &body.replace("@TURN@", &self.turn.to_string()))?;
        let until = std::time::Instant::now() + PATIENCE;
        let answer = loop {
            match self.answers.recv_timeout(until.saturating_duration_since(std::time::Instant::now())) {
                // An answer that came too late for an earlier question.
                Ok(said) if said.turn != self.turn => {}
                Ok(said) => break Ok(said),
                Err(_) => break Err("KDE did not answer.".to_string()),
            }
        };
        self.unload(NAME);
        answer.and_then(|said| if said.problem.is_empty() { Ok(said) } else { Err(said.problem) })
    }
}

impl Mover for Kwin {
    fn front(&mut self) -> Result<Window, String> {
        let window = self.ask(FRONT)?.window.ok_or("No window is in front.")?;
        if window.full {
            return Err("This window fills the whole screen. Leave full screen first.".into());
        }
        Ok(Window { id: window.id, frame: rect(window.frame) })
    }

    fn areas(&mut self) -> Vec<Area> {
        let said = self.ask(AREAS).map(|s| s.areas).unwrap_or_default();
        // KDE takes the scale out itself, so its units are points.
        said.into_iter().map(|a| Area { id: a.id, screen: rect(a.screen), work: rect(a.work), unit: 1.0 }).collect()
    }

    fn put(&mut self, window: &Window, to: Rect) -> Result<(), String> {
        // It goes into a script, so nothing but an id may be in there.
        if !window.id.chars().all(|c| c.is_ascii_alphanumeric() || "{}-".contains(c)) {
            return Err("This window cannot be moved.".into());
        }
        let number = |n: f32| (n as i32).to_string();
        let filled = [("@ID@", window.id.clone()), ("@X@", number(to.left())), ("@Y@", number(to.top())), ("@W@", number(to.width())), ("@H@", number(to.height()))];
        self.ask(&filled.iter().fold(PUT.to_string(), |script, (name, value)| script.replace(name, value))).map(|_| ())
    }

    fn watch(&mut self, on: bool) {
        if !on {
            self.unload(DRAGS_NAME);
        } else if let Err(e) = self.load(DRAGS_NAME, DRAGS) {
            eprintln!("dragging windows to the top does not work: {e}");
        }
    }
}

// ---------------------------------------------------------------- X11

/// Talks to the window manager in the words of the EWMH standard.
struct X11Windows {
    conn: RustConnection,
    root: XWindow,
    screen: usize,
}

fn lost(e: impl std::fmt::Display) -> String {
    format!("The window system did not answer: {e}")
}

/// Left, right, top and bottom.
type Sides = [f32; 4];

fn grow(r: Rect, [left, right, top, bottom]: Sides) -> Rect {
    Rect::from_min_max(r.min - Vec2::new(left, top), r.max + Vec2::new(right, bottom))
}

/// What panels leave free of a screen. `struts` are theirs: how far each reaches in from the
/// edges of the whole desktop, and from where to where along them.
fn free_room(screen: Rect, desktop: Vec2, struts: &[[f32; 12]]) -> Rect {
    let mut free = screen;
    for [left, right, top, bottom, left_from, left_to, right_from, right_to, top_from, top_to, bottom_from, bottom_to] in struts {
        let meets = |from: &f32, to: &f32, a: f32, b: f32| *from < b && *to >= a;
        if *left > screen.left() && *left < screen.right() && meets(left_from, left_to, screen.top(), screen.bottom()) {
            free.min.x = free.min.x.max(*left);
        }
        let edge = desktop.x - right;
        if *right > 0.0 && edge < screen.right() && edge > screen.left() && meets(right_from, right_to, screen.top(), screen.bottom()) {
            free.max.x = free.max.x.min(edge);
        }
        if *top > screen.top() && *top < screen.bottom() && meets(top_from, top_to, screen.left(), screen.right()) {
            free.min.y = free.min.y.max(*top);
        }
        let edge = desktop.y - bottom;
        if *bottom > 0.0 && edge < screen.bottom() && edge > screen.top() && meets(bottom_from, bottom_to, screen.left(), screen.right()) {
            free.max.y = free.max.y.min(edge);
        }
    }
    free
}

impl X11Windows {
    fn connect() -> Result<X11Windows, String> {
        let (conn, screen) = x11rb::connect(None).map_err(lost)?;
        let root = conn.setup().roots.get(screen).ok_or("No screen was found.")?.root;
        Ok(X11Windows { conn, root, screen })
    }

    fn atom(&self, name: &str) -> Option<u32> {
        self.conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok().map(|r| r.atom)
    }

    /// The numbers in a property. Empty when it is not there.
    fn numbers(&self, window: XWindow, name: &str) -> Vec<u32> {
        let read = || {
            let reply = self.conn.get_property(false, window, self.atom(name)?, AtomEnum::ANY, 0, 1024).ok()?.reply().ok()?;
            let numbers = reply.value32()?.collect();
            Some(numbers)
        };
        read().unwrap_or_default()
    }

    fn text(&self, window: XWindow, name: &str) -> String {
        let read = || Some(self.conn.get_property(false, window, self.atom(name)?, AtomEnum::ANY, 0, 256).ok()?.reply().ok()?.value);
        String::from_utf8_lossy(&read().unwrap_or_default()).into_owned()
    }

    fn is_launcher(&self, window: XWindow) -> bool {
        self.text(window, "WM_CLASS").to_lowercase().contains(crate::APP_ID) && !self.text(window, "_NET_WM_NAME").ends_with("Settings")
    }

    fn has(&self, window: XWindow, property: &str, value: &str) -> bool {
        self.atom(value).is_some_and(|v| self.numbers(window, property).contains(&v))
    }

    /// Something a person works in, and not a panel or the desktop.
    fn is_normal(&self, window: XWindow) -> bool {
        let kinds = self.numbers(window, "_NET_WM_WINDOW_TYPE");
        let odd = ["DESKTOP", "DOCK", "NOTIFICATION", "SPLASH"].iter().filter_map(|k| self.atom(&format!("_NET_WM_WINDOW_TYPE_{k}")));
        !odd.into_iter().any(|k| kinds.contains(&k)) && !self.has(window, "_NET_WM_STATE", "_NET_WM_STATE_HIDDEN")
    }

    fn sides(&self, window: XWindow, name: &str) -> Sides {
        let n: Vec<f32> = self.numbers(window, name).iter().map(|n| *n as f32).collect();
        n.try_into().unwrap_or_default()
    }

    /// How much larger the window looks than the part the program draws. Programs with their
    /// own title bar draw a shadow too, and that does not count.
    fn border(&self, window: XWindow) -> Sides {
        let (frame, shadow) = (self.sides(window, "_NET_FRAME_EXTENTS"), self.sides(window, "_GTK_FRAME_EXTENTS"));
        std::array::from_fn(|i| frame[i] - shadow[i])
    }

    fn frame(&self, window: XWindow) -> Option<Rect> {
        let size = self.conn.get_geometry(window).ok()?.reply().ok()?;
        let at = self.conn.translate_coordinates(window, self.root, 0, 0).ok()?.reply().ok()?;
        let inner = Rect::from_min_size(Pos2::new(at.dst_x.into(), at.dst_y.into()), Vec2::new(size.width.into(), size.height.into()));
        Some(grow(inner, self.border(window)))
    }

    fn front(&self) -> Option<Window> {
        let active = self.numbers(self.root, "_NET_ACTIVE_WINDOW").first().copied().filter(|w| *w != 0)?;
        let window = if self.is_launcher(active) {
            let all = self.numbers(self.root, "_NET_CLIENT_LIST_STACKING");
            all.into_iter().rev().find(|w| !self.is_launcher(*w) && self.is_normal(*w))?
        } else {
            active
        };
        self.is_normal(window).then_some(())?;
        Some(Window { id: window.to_string(), frame: self.frame(window)? })
    }

    fn areas(&self) -> Vec<Area> {
        let desktop = self.conn.get_geometry(self.root).ok().and_then(|g| g.reply().ok()).map(|g| Vec2::new(g.width.into(), g.height.into())).unwrap_or_default();
        let panels = self.numbers(self.root, "_NET_CLIENT_LIST");
        let struts: Vec<[f32; 12]> = panels.iter().filter_map(|w| self.numbers(*w, "_NET_WM_STRUT_PARTIAL").iter().map(|n| *n as f32).collect::<Vec<_>>().try_into().ok()).collect();
        screens().into_iter().map(|s| Area { work: free_room(s.rect, desktop, &struts), id: s.id, screen: s.rect, unit: s.unit }).collect()
    }

    fn send(&self, window: XWindow, kind: &str, data: [u32; 5]) -> Result<(), String> {
        let kind = self.atom(kind).ok_or("The window system did not answer.")?;
        let event = ClientMessageEvent::new(32, window, kind, data);
        self.conn.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, event).map_err(lost)?.check().map_err(lost)
    }

    fn put(&self, window: &Window, to: Rect) -> Result<(), String> {
        let id: XWindow = window.id.parse().map_err(|_| "The window is gone.")?;
        if self.has(id, "_NET_WM_STATE", "_NET_WM_STATE_FULLSCREEN") {
            return Err("This window fills the whole screen. Leave full screen first.".into());
        }
        if !self.has(self.root, "_NET_SUPPORTED", "_NET_MOVERESIZE_WINDOW") {
            return Err("Your window manager does not take such requests.".into());
        }
        const REMOVE: u32 = 0;
        /// A person asked for it, through a program.
        const FROM_A_PAGER: u32 = 2;
        let (wide, high) = (self.atom("_NET_WM_STATE_MAXIMIZED_HORZ").unwrap_or(0), self.atom("_NET_WM_STATE_MAXIMIZED_VERT").unwrap_or(0));
        self.send(id, "_NET_WM_STATE", [REMOVE, wide, high, FROM_A_PAGER, 0])?;
        // The position means the part the program draws, and all four numbers count.
        const STATIC_GRAVITY: u32 = 10;
        let border = self.border(id);
        let inner = grow(to, border.map(|side| -side));
        let number = |n: f32| n.round() as i32 as u32;
        let flags = STATIC_GRAVITY | 0xF << 8 | FROM_A_PAGER << 12;
        self.send(id, "_NET_MOVERESIZE_WINDOW", [flags, number(inner.left()), number(inner.top()), number(inner.width().max(1.0)), number(inner.height().max(1.0))])
    }
}

fn has_compositor() -> Option<bool> {
    let x = X11Windows::connect().ok()?;
    let owner = x.conn.get_selection_owner(x.atom(&format!("_NET_WM_CM_S{}", x.screen))?).ok()?.reply().ok()?.owner;
    Some(owner != x11rb::NONE)
}

struct X11Mover {
    x: X11Windows,
    bar: bool,
    on: Arc<AtomicBool>,
    tell: Tell,
}

impl Mover for X11Mover {
    fn front(&mut self) -> Result<Window, String> {
        self.x.front().ok_or_else(|| "No window is in front.".into())
    }

    fn areas(&mut self) -> Vec<Area> {
        self.x.areas()
    }

    fn put(&mut self, window: &Window, to: Rect) -> Result<(), String> {
        self.x.put(window, to)
    }

    fn watch(&mut self, on: bool) {
        self.on.store(false, Ordering::Relaxed);
        if let (true, true, Ok(eyes)) = (on, self.bar, X11Windows::connect()) {
            self.on = Arc::new(AtomicBool::new(true));
            drags::follow(eyes, self.on.clone(), self.tell.clone());
        }
    }
}

impl Eyes for X11Windows {
    fn hand(&mut self) -> Option<Hand> {
        let p = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        Some(Hand { down: p.mask.contains(KeyButMask::BUTTON1), at: Pos2::new(p.root_x.into(), p.root_y.into()), look: true })
    }

    fn front(&mut self) -> Option<Window> {
        X11Windows::front(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_scripts_say_is_understood() {
        let said = |text: &str| serde_json::from_str::<Said>(text).unwrap();
        assert_eq!(said(r#"{"moving":[5,6.5]}"#).drag(), Some(Drag::Moving(Pos2::new(5.0, 6.5))));
        let dropped = r#"{"dropped":[5,6],"window":{"id":"{a-1}","frame":[1,2,30,40]},"now":[9,2,30,40]}"#;
        assert!(matches!(said(dropped).drag(), Some(Drag::Dropped { window, .. }) if window.frame == rect([1.0, 2.0, 30.0, 40.0])));
        assert_eq!(said(&dropped.replace("[9,", "[1,")).drag(), Some(Drag::Ended));
        let answer = said(r#"{"turn":7,"window":null}"#);
        assert!(answer.drag().is_none() && answer.turn == 7 && answer.window.is_none());
    }

    #[test]
    fn panels_take_room_from_their_own_screen_only() {
        let (left, right) = (rect([0.0, 0.0, 1920.0, 1080.0]), rect([1920.0, 0.0, 2560.0, 1440.0]));
        let desktop = Vec2::new(4480.0, 1440.0);
        // A panel under the right screen, and a bar above the left one.
        let struts = [[0., 0., 0., 48., 0., 0., 0., 0., 0., 0., 1920., 4479.], [0., 0., 30., 0., 0., 0., 0., 0., 0., 1919., 0., 0.]];
        assert_eq!(free_room(left, desktop, &struts), rect([0.0, 30.0, 1920.0, 1050.0]));
        assert_eq!(free_room(right, desktop, &struts), rect([1920.0, 0.0, 2560.0, 1392.0]));
        // The left screen is shorter: a panel below it reaches up past the unused strip.
        let below = [[0., 0., 0., 400., 0., 0., 0., 0., 0., 0., 0., 1919.]];
        assert_eq!(free_room(left, desktop, &below), rect([0.0, 0.0, 1920.0, 1040.0]));
    }
}
