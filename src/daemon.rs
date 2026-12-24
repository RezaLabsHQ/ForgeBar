//! Background helper (`forgebar --daemon`), the always-running part: watches the
//! clipboard, owns copied text, listens for Alt+Space and keeps the file index fresh.

use std::sync::mpsc;
use std::time::{Duration, Instant};

enum Req {
    Copy(String),
    Paste(String),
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

fn clipboard_loop(rx: mpsc::Receiver<Req>) {
    let mut settings = crate::settings::Settings::load();
    let mut settings_at = Instant::now();
    let mut clipboard = arboard::Clipboard::new().ok();
    let mut last_text: Option<String> = clipboard.as_mut().and_then(|c| c.get_text().ok());

    loop {
        while let Ok(req) = rx.try_recv() {
            let (text, paste) = match req {
                Req::Copy(t) => (t, false),
                Req::Paste(t) => (t, true),
            };
            if clipboard.is_none() {
                clipboard = arboard::Clipboard::new().ok();
            }
            if let Some(cb) = clipboard.as_mut() {
                if cb.set_text(text.clone()).is_ok() {
                    if settings.clipboard_enabled {
                        crate::clipboard::record(&text, settings.keep_days);
                    }
                    last_text = Some(text.clone());
                }
            }
            if paste {
                // Give the launcher time to close so focus returns to the previous app.
                std::thread::sleep(Duration::from_millis(180));
                if !crate::platform::simulate_paste() {
                    crate::platform::notify("Copied to clipboard", crate::platform::PASTE_HELP);
                }
            }
        }

        if settings_at.elapsed() > Duration::from_secs(20) {
            settings = crate::settings::Settings::load();
            settings_at = Instant::now();
        }

        if settings.clipboard_enabled {
            if clipboard.is_none() {
                clipboard = arboard::Clipboard::new().ok();
            }
            if let Some(cb) = clipboard.as_mut() {
                if let Ok(t) = cb.get_text() {
                    if Some(&t) != last_text.as_ref() {
                        // Passwords copied from a password manager never reach the disk.
                        if !crate::platform::clipboard_is_secret() {
                            crate::clipboard::record(&t, settings.keep_days);
                        }
                        last_text = Some(t);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
