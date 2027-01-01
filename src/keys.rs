//! The helper's side of shortcuts: asks the system to listen for them, and does what a press
//! stands for. The settings window talks to this part when shortcuts change.

use crate::hotkey::{Combo, Report, Shortcuts, OPEN};
use crate::settings::Settings;
use crate::{items, platform};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// A shortcut for the system to listen for. `name` is what its own settings may show.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub item: String,
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub name: String,
    pub combo: Combo,
}

/// Listen for exactly these from now on, and say how that went.
pub struct Order {
    pub wanted: Vec<Wanted>,
    /// The person changed something just now, so the desktop's own settings may be changed.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub chosen: bool,
    pub reply: mpsc::Sender<Report>,
}

/// How long the settings window may hold the shortcuts back while it records new ones. It
/// could be closed or crash in the middle, and they must come back then.
const LONGEST_PAUSE: Duration = Duration::from_secs(20);
/// Asking every shortcut of GNOME takes a while.
const PATIENCE: Duration = Duration::from_secs(10);

/// Gives the orders.
#[derive(Clone)]
pub struct Desk {
    orders: mpsc::Sender<Order>,
    paused: Arc<Mutex<Option<Instant>>>,
}

impl Desk {
    pub fn new() -> (Desk, mpsc::Receiver<Order>) {
        let (orders, rx) = mpsc::channel();
        (Desk { orders, paused: Arc::default() }, rx)
    }

    fn order(&self, shortcuts: &Shortcuts, chosen: bool) -> Report {
        let (reply, answer) = mpsc::channel();
        let sent = self.orders.send(Order { wanted: with_names(shortcuts), chosen, reply });
        let lost = || Report { note: "The helper could not set up the shortcuts.".into(), ..Report::default() };
        sent.ok().and_then(|()| answer.recv_timeout(PATIENCE).ok()).unwrap_or_else(lost)
    }

    /// Use the shortcuts in the settings.
    pub fn apply(&self, chosen: bool) -> Report {
        if let Ok(mut paused) = self.paused.lock() {
            *paused = None;
        }
        self.order(&Settings::load().shortcuts, chosen)
    }

    /// Let go of all keys for a moment, so the settings window can record them.
    pub fn pause(&self) {
        let since = Instant::now();
        if let Ok(mut paused) = self.paused.lock() {
            *paused = Some(since);
        }
        self.order(&Shortcuts::none(), false);
        let desk = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(LONGEST_PAUSE);
            if desk.paused.lock().is_ok_and(|p| *p == Some(since)) {
                desk.apply(false);
            }
        });
    }

    /// Before the helper stops: a desktop must not keep keys nobody answers to.
    pub fn stop(&self) {
        self.order(&Shortcuts::none(), false);
    }
}

fn with_names(shortcuts: &Shortcuts) -> Vec<Wanted> {
    let others = shortcuts.iter().any(|(item, _)| item != OPEN);
    let known = if others { items::everything(&Settings::load()) } else { Vec::new() };
    let name = |item: &str| match known.iter().find(|i| i.key == item) {
        _ if item == OPEN => "Open ForgeBar".to_string(),
        Some(i) => i.name.clone(),
        None => items::fallback_name(item),
    };
    shortcuts.iter().map(|(item, combo)| Wanted { item: item.into(), name: name(item), combo }).collect()
}

/// Does what the keys stand for.
type Start = Box<dyn Fn(&str) + Send + Sync>;

/// Passes presses on, once for each: held keys repeat.
pub struct Presses {
    last: Mutex<Option<(String, Instant)>>,
    start: Start,
}

impl Presses {
    fn new(start: impl Fn(&str) + Send + Sync + 'static) -> Presses {
        Presses { last: Mutex::default(), start: Box::new(start) }
    }

    fn hit(&self, item: &str) {
        if self.is_new(item, Instant::now()) {
            (self.start)(item);
        }
    }

    fn is_new(&self, item: &str, now: Instant) -> bool {
        let Ok(mut last) = self.last.lock() else { return false };
        let held = last.as_ref().is_some_and(|(before, at)| before == item && now.duration_since(*at) < Duration::from_millis(250));
        *last = Some((item.into(), now));
        !held
    }
}

/// Open ForgeBar or an item in a process of its own.
pub fn open(item: &str) {
    let args = if item == OPEN { vec!["--toggle".to_string()] } else { vec!["--run".to_string(), item.to_string()] };
    let _ = platform::spawn_detached(&platform::self_exe(), &args);
}

/// Listen for keys on a thread of its own, and do `work` on this one. Each press goes to
/// `start` with its item.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn run_with_keys(orders: mpsc::Receiver<Order>, start: impl Fn(&str) + Send + Sync + 'static, work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let presses = Presses::new(start);
        platform::listen_for_keys(orders, Arc::new(move |item: &str| presses.hit(item)));
    });
    work();
}

/// Windows and macOS deliver keys to an event loop on the main thread, so `work` gets its
/// own thread there.
#[cfg(any(windows, target_os = "macos"))]
pub fn run_with_keys(orders: mpsc::Receiver<Order>, start: impl Fn(&str) + Send + Sync + 'static, work: impl FnOnce() + Send + 'static) {
    use winit::event_loop::{ControlFlow, EventLoop};
    let worker = std::thread::spawn(work);
    let mut builder = EventLoop::<Order>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        // No Dock icon for the helper, and never take focus: the launcher would lose it and close.
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
    }
    if let (Ok(events), Ok(manager)) = (builder.build(), global_hotkey::GlobalHotKeyManager::new()) {
        let wake = events.create_proxy();
        std::thread::spawn(move || {
            while let Ok(order) = orders.recv() {
                if wake.send_event(order).is_err() {
                    return;
                }
            }
        });
        let registered = Arc::new(Mutex::new(Vec::new()));
        let theirs = registered.clone();
        let presses = Presses::new(start);
        std::thread::spawn(move || listen(&theirs, &presses));
        events.set_control_flow(ControlFlow::Wait);
        let _ = events.run_app(&mut Helper {
            manager,
            registered,
            #[cfg(target_os = "macos")]
            menu_bar: None,
        });
    }
    let _ = worker.join();
}

/// The keys the system listens for now, and what each opens.
#[cfg(any(windows, target_os = "macos"))]
type Registered = Arc<Mutex<Vec<(global_hotkey::hotkey::HotKey, String)>>>;

#[cfg(any(windows, target_os = "macos"))]
fn listen(registered: &Registered, presses: &Presses) {
    use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
    while let Ok(event) = GlobalHotKeyEvent::receiver().recv() {
        let item = registered.lock().ok().and_then(|all| all.iter().find(|(key, _)| key.id() == event.id).map(|(_, item)| item.clone()));
        if let Some(item) = item.filter(|_| event.state == HotKeyState::Pressed) {
            presses.hit(&item);
        }
    }
}

/// What lives on the helper's main thread.
#[cfg(any(windows, target_os = "macos"))]
struct Helper {
    manager: global_hotkey::GlobalHotKeyManager,
    registered: Registered,
    #[cfg(target_os = "macos")]
    menu_bar: Option<platform::MenuBar>,
}

#[cfg(any(windows, target_os = "macos"))]
impl Helper {
    fn apply(&self, wanted: &[Wanted]) -> Report {
        let mut report = Report::default();
        let Ok(mut registered) = self.registered.lock() else { return report };
        for (key, _) in registered.drain(..) {
            let _ = self.manager.unregister(key);
        }
        for w in wanted {
            let key = w.combo.code().parse::<global_hotkey::hotkey::HotKey>().ok().filter(|key| self.manager.register(*key).is_ok());
            match key {
                Some(key) => registered.push((key, w.item.clone())),
                None => drop(report.problems.insert(w.item.clone(), "Another program or your system already uses these keys".into())),
            }
        }
        report
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl winit::application::ApplicationHandler<Order> for Helper {
    fn resumed(&mut self, _: &winit::event_loop::ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        self.menu_bar.get_or_insert_with(platform::MenuBar::new);
    }

    fn user_event(&mut self, _: &winit::event_loop::ActiveEventLoop, order: Order) {
        let report = self.apply(&order.wanted);
        #[cfg(target_os = "macos")]
        if let Some(menu_bar) = &self.menu_bar {
            menu_bar.show_keys(order.wanted.iter().find(|w| w.item == OPEN).map(|w| w.combo));
        }
        let _ = order.reply.send(report);
    }

    #[cfg(target_os = "macos")]
    fn about_to_wait(&mut self, _: &winit::event_loop::ActiveEventLoop) {
        if let Some(menu_bar) = &mut self.menu_bar {
            menu_bar.check_reopened();
        }
    }

    fn window_event(&mut self, _: &winit::event_loop::ActiveEventLoop, _: winit::window::WindowId, _: winit::event::WindowEvent) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_key_counts_once() {
        let p = Presses::new(|_| {});
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(p.is_new("a", at(0)));
        assert!(!p.is_new("a", at(200)) && !p.is_new("a", at(400)), "still held");
        assert!(p.is_new("b", at(410)), "another shortcut right after");
        assert!(p.is_new("a", at(420)) && p.is_new("a", at(900)));
    }

    #[test]
    fn orders_are_answered_and_a_lost_listener_is_noticed() {
        let (desk, orders) = Desk::new();
        std::thread::spawn(move || {
            let order: Order = orders.recv().unwrap();
            assert_eq!(order.wanted[0].name, "Open ForgeBar");
            order.reply.send(Report { needs_setup: true, ..Report::default() }).unwrap();
        });
        assert!(desk.order(&Shortcuts::default(), true).needs_setup);
        assert!(!desk.order(&Shortcuts::default(), true).note.is_empty());
    }
}
