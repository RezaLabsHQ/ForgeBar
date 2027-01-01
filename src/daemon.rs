//! Background helper (`forgebar --daemon`), the always-running part: watches the
//! clipboard, owns copied text, listens for Alt+Space and keeps the file index fresh.

use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long the app that was in front needs to get the focus back.
const FOCUS_RETURNS: Duration = Duration::from_millis(180);

enum Req {
    Copy(String),
    Paste(String),
    /// The settings changed.
    Reload,
}

/// Tell the helper that the settings changed, so switching something off counts at once.
pub fn reload() {
    std::thread::spawn(|| crate::ipc::send(&crate::ipc::daemon_socket(), "reload"));
}

pub fn ensure_running() {
    if crate::ipc::is_alive(&crate::ipc::daemon_socket()) {
        return;
    }
    let _ = crate::platform::spawn_detached(&crate::platform::self_exe(), &["--daemon".to_string()]);
}

/// Ask the helper to put text on the clipboard (it stays alive to serve it).
pub fn copy(text: &str) -> Result<(), String> {
    via_daemon("copy", text)
}

/// Copy, then press Ctrl+V in the app that gets focus back.
pub fn paste(text: &str) -> Result<(), String> {
    via_daemon("paste", text)
}

fn via_daemon(cmd: &str, text: &str) -> Result<(), String> {
    let msg = format!("{cmd}\n{text}");
    if crate::ipc::send(&crate::ipc::daemon_socket(), &msg).is_ok() {
        return Ok(());
    }
    // Helper not running: set the clipboard from this process and keep it a moment.
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(text.to_string()).map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(400));
    if cmd == "paste" {
        ensure_running();
    }
    Ok(())
}

/// Opens the launcher on each press, ignoring key repeats.
#[derive(Default)]
struct Presses {
    last: Option<Instant>,
}

impl Presses {
    fn hit(&mut self) {
        if self.last.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
            let _ = crate::platform::spawn_detached(&crate::platform::self_exe(), &["--toggle".to_string()]);
        }
        self.last = Some(Instant::now());
    }
}

/// Listen for Alt+Space and run the clipboard work. Never returns.
#[cfg(not(any(windows, target_os = "macos")))]
fn run_with_hotkey(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(|| {
        let mut presses = Presses::default();
        if let Err(e) = crate::platform::listen_alt_space(|| presses.hit()) {
            // Not fatal: the desktop's own shortcut can still run `forgebar --toggle`.
            eprintln!("ForgeBar does not listen for Alt+Space: {e}");
        }
    });
    work();
}

/// Windows and macOS deliver hotkeys to an event loop on the main thread, so the
/// clipboard work moves to its own thread there.
#[cfg(any(windows, target_os = "macos"))]
fn run_with_hotkey(work: impl FnOnce() + Send + 'static) {
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    #[derive(Default)]
    struct Idle {
        #[cfg(target_os = "macos")]
        menu_bar: Option<crate::platform::MenuBar>,
    }
    impl winit::application::ApplicationHandler for Idle {
        fn resumed(&mut self, _: &ActiveEventLoop) {
            #[cfg(target_os = "macos")]
            self.menu_bar.get_or_insert_with(crate::platform::MenuBar::new);
        }
        #[cfg(target_os = "macos")]
        fn about_to_wait(&mut self, _: &ActiveEventLoop) {
            if let Some(m) = &mut self.menu_bar {
                m.check_reopened();
            }
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: winit::window::WindowId, _: winit::event::WindowEvent) {}
    }
    let worker = std::thread::spawn(work);
    let mut builder = EventLoop::builder();
    #[cfg(target_os = "macos")]
    {
        // No Dock icon for the helper, and never take focus: the launcher would lose it and close.
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
    }
    if let (Ok(events), Ok(manager)) = (builder.build(), global_hotkey::GlobalHotKeyManager::new()) {
        use global_hotkey::hotkey::{Code, HotKey, Modifiers};
        use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
        let key = HotKey::new(Some(Modifiers::ALT), Code::Space);
        if manager.register(key).is_ok() {
            std::thread::spawn(move || {
                let mut presses = Presses::default();
                while let Ok(ev) = GlobalHotKeyEvent::receiver().recv() {
                    if ev.id == key.id() && ev.state == HotKeyState::Pressed {
                        presses.hit();
                    }
                }
            });
        } else {
            eprintln!("ForgeBar could not register its shortcut: another program may use it.");
        }
        events.set_control_flow(ControlFlow::Wait);
        let _ = events.run_app(&mut Idle::default());
    }
    let _ = worker.join();
}

fn start_index_thread() {
    std::thread::spawn(|| loop {
        let s = crate::settings::Settings::load();
        let paths = crate::files::build_index(&s.search_roots(), s.file_search_hidden);
        crate::files::save_cache(&paths);
        #[cfg(windows)]
        crate::platform::refresh_app_cache();
        std::thread::sleep(Duration::from_secs(15 * 60));
    });
}

pub fn run() {
    let (handler_tx, rx) = mpsc::channel::<Req>();
    let listening = crate::ipc::listen(&crate::ipc::daemon_socket(), move |cmd, payload| match cmd {
        "copy" => {
            let _ = handler_tx.send(Req::Copy(payload.to_string()));
            "ok".into()
        }
        "paste" => {
            let _ = handler_tx.send(Req::Paste(payload.to_string()));
            "ok".into()
        }
        "reload" => {
            let _ = handler_tx.send(Req::Reload);
            "ok".into()
        }
        "quit" => {
            std::process::exit(0);
        }
        _ => "unknown".into(),
    });
    if listening.is_err() {
        // Another helper is already running.
        return;
    }

    start_index_thread();
    run_with_hotkey(move || clipboard_loop(rx));
}

/// How often the clipboard is looked at.
const LOOK: Duration = Duration::from_millis(500);
/// How often entries past their time are taken off the disk.
const TIDY: Duration = Duration::from_secs(60 * 60);

fn clipboard_loop(rx: mpsc::Receiver<Req>) {
    let mut settings = crate::settings::Settings::load();
    let mut clipboard = arboard::Clipboard::new().ok();
    let mut watch = crate::clipboard::Watch::starting_with(clipboard.as_mut().and_then(|c| c.get_text().ok()));
    let mut tidied: Option<Instant> = None;

    loop {
        let request = rx.recv_timeout(LOOK);
        if clipboard.is_none() {
            clipboard = arboard::Clipboard::new().ok();
        }
        match request {
            Ok(Req::Reload) => {
                settings = crate::settings::Settings::load();
                tidied = None;
            }
            Ok(Req::Copy(text)) => put(&mut clipboard, text, &settings, &mut watch),
            Ok(Req::Paste(text)) => {
                put(&mut clipboard, text, &settings, &mut watch);
                // Give the launcher time to close so focus returns to the previous app.
                std::thread::sleep(FOCUS_RETURNS);
                if !crate::platform::simulate_paste() {
                    crate::platform::notify("Copied to clipboard", crate::platform::PASTE_HELP);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }

        if tidied.is_none_or(|t| t.elapsed() > TIDY) {
            crate::clipboard::forget_old(settings.keep_days);
            tidied = Some(Instant::now());
        }
        let Some(cb) = clipboard.as_mut().filter(|_| settings.clipboard_enabled) else { continue };
        let Ok(text) = cb.get_text() else { continue };
        // Passwords copied from a password manager never reach the disk. The text is read
        // again after the check, which looked at whatever was on the clipboard by then.
        if watch.is_worth_saving(&text, crate::platform::clipboard_is_secret) && cb.get_text().is_ok_and(|now| now == text) {
            crate::clipboard::record(&text, settings.keep_days);
        }
    }
}

/// Put text on the clipboard for the launcher, and keep it like any other copy.
fn put(clipboard: &mut Option<arboard::Clipboard>, text: String, settings: &crate::settings::Settings, watch: &mut crate::clipboard::Watch) {
    if clipboard.as_mut().is_some_and(|cb| cb.set_text(text.clone()).is_ok()) {
        if settings.clipboard_enabled {
            crate::clipboard::record(&text, settings.keep_days);
        }
        watch.saw(text);
    }
}
