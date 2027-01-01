//! Background helper (`forgebar --daemon`), the always-running part: watches the
//! clipboard, owns copied text, listens for shortcuts, arranges windows and keeps the file
//! index fresh.

use crate::arrange::Arranger;
use crate::hotkey::Report;
use crate::keys::{self, run_with_keys, Desk};
use crate::zones::Place;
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

/// What the settings window can ask about shortcuts.
#[derive(Clone, Copy, Debug)]
pub enum Keys {
    /// The person changed them: use what is saved now.
    Changed,
    /// Only find out how they are doing.
    Check,
    /// Let go of them while new ones are recorded.
    Pause,
}

/// Ask the helper about shortcuts, starting it when needed. This can take a few seconds, so
/// never call it on a window's thread.
pub fn shortcuts(what: Keys) -> Result<Report, String> {
    ensure_running();
    let command = match what {
        Keys::Changed => "shortcuts",
        Keys::Check => "check-shortcuts",
        Keys::Pause => "pause-shortcuts",
    };
    for _ in 0..20 {
        if let Ok(answer) = crate::ipc::send_patiently(&crate::ipc::daemon_socket(), command, Duration::from_secs(12)) {
            return serde_json::from_str(&answer).map_err(|_| "The helper is from another version. Quit ForgeBar and open it again.".to_string());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err("The helper is not running, so shortcuts do not work. Open ForgeBar once to start it.".into())
}

/// Ask the helper to move the window that is in front once ours is gone.
pub fn arrange(place: &Place) -> Result<(), String> {
    let asked = crate::ipc::send(&crate::ipc::daemon_socket(), &format!("arrange\n{}", place.id));
    match asked.as_deref() {
        Ok("ok") => Ok(()),
        _ => {
            ensure_running();
            Err("The helper was not running. Try again in a moment.".into())
        }
    }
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
    let (desk, orders) = Desk::new();
    let arranger = Arranger::start();
    let (theirs, mover) = (desk.clone(), arranger.clone());
    let listening = crate::ipc::listen(&crate::ipc::daemon_socket(), move |cmd, payload| match cmd {
        "copy" => {
            let _ = handler_tx.send(Req::Copy(payload.to_string()));
            "ok".into()
        }
        "paste" => {
            let _ = handler_tx.send(Req::Paste(payload.to_string()));
            "ok".into()
        }
        "arrange" => match Place::find(payload) {
            Some(place) => {
                mover.place(place, FOCUS_RETURNS);
                "ok".into()
            }
            None => "unknown".into(),
        },
        "reload" => {
            mover.reload();
            let _ = handler_tx.send(Req::Reload);
            "ok".into()
        }
        "shortcuts" => answer(&theirs.apply(true)),
        "check-shortcuts" => answer(&theirs.apply(false)),
        "pause-shortcuts" => {
            theirs.pause();
            answer(&Report::default())
        }
        "quit" => {
            theirs.stop();
            mover.stop();
            std::process::exit(0);
        }
        _ => "unknown".into(),
    });
    if listening.is_err() {
        // Another helper is already running.
        return;
    }

    start_index_thread();
    // Windows are arranged right here, without the time a new process takes.
    let pressed = move |item: &str| match Place::of_item(item) {
        Some(place) => arranger.place(place, Duration::ZERO),
        None => keys::open(item),
    };
    run_with_keys(orders, pressed, move || {
        std::thread::spawn(move || desk.apply(false));
        clipboard_loop(rx);
    });
}

fn answer(report: &Report) -> String {
    serde_json::to_string(report).unwrap_or_default()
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
