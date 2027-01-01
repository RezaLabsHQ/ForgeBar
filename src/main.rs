//! ForgeBar — a keyboard launcher for Linux, Windows and macOS by RezaLabsHQ.
//!
//! Process model:
//! * `forgebar --daemon`  background helper: clipboard history, shortcuts that work
//!   everywhere, file index, clipboard ownership for copy/paste actions.
//! * `forgebar` / `forgebar --toggle`  opens the launcher window, or closes it if open.
//! * `forgebar --run ITEM`  opens one item, such as `app:firefox.desktop`; this is what
//!   shortcuts do.
//! * `forgebar --settings`  the settings window. `--shortcut ITEM` opens it at that
//!   item's shortcut.
//! * `forgebar --screenshot out.png`  draws ~120 frames, saves a PNG and exits.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod ai;
mod apps;
mod arrange;
mod calc;
mod bookmarks;
mod clipboard;
mod daemon;
mod drags;
mod dropbar;
mod emoji;
mod files;
mod hotkey;
mod icons;
mod ipc;
mod items;
mod keys;
mod launcher;
mod logo;
mod platform;
mod screens;
mod search;
mod secrets;
mod settings;
mod settings_ui;
mod shelf;
mod snippets;
mod store;
mod theme;
mod ui;
mod usage;
mod zones;

use std::path::PathBuf;

pub const APP_NAME: &str = "ForgeBar";
pub const APP_ID: &str = "forgebar";
pub const PUBLISHER: &str = "RezaLabsHQ";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

enum Mode {
    Toggle,
    Run(String),
    Daemon,
    Settings,
    Screenshot(PathBuf),
    /// Draws the places for the helper, which starts this itself.
    DropBar,
    Quit,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = Mode::Toggle;
    let mut screenshot_settings = false;
    let mut screenshot_bar = false;
    let mut shortcut_for: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--daemon" => mode = Mode::Daemon,
            "--settings" => mode = Mode::Settings,
            "--toggle" | "--show" => mode = Mode::Toggle,
            "--quit" => mode = Mode::Quit,
            "--screenshot-settings" => screenshot_settings = true,
            "--screenshot-drop-bar" => screenshot_bar = true,
            "--drop-bar" => mode = Mode::DropBar,
            "--screenshot" => {
                mode = Mode::Screenshot(PathBuf::from(value(&args, i, "a file name")));
                i += 1;
            }
            "--run" => {
                mode = Mode::Run(value(&args, i, "an item, such as app:firefox.desktop"));
                i += 1;
            }
            "--shortcut" => {
                shortcut_for = Some(value(&args, i, "an item, such as app:firefox.desktop"));
                i += 1;
            }
            "--version" | "-V" => {
                println!("{APP_NAME} {VERSION} by {PUBLISHER}");
                return;
            }
            "--help" | "-h" => {
                println!(
                    "{APP_NAME} {VERSION} by {PUBLISHER}\n\n\
                     Usage: forgebar [--toggle | --run ITEM | --settings | --daemon | --quit | --screenshot FILE.png]\n\n\
                     Choose the keys that open it in Settings > Shortcuts. Where your desktop keeps\n\
                     keys to itself, bind `forgebar --toggle` or `forgebar --run ITEM` there."
                );
                return;
            }
            other => eprintln!("ignoring unknown option {other}"),
        }
        i += 1;
    }

    // The window is always on top, positioned by the app and reads the
    // clipboard in the background. Wayland allows none of these to normal apps, so
    // the windows run through X11 (XWayland on a Wayland desktop).
    platform::prepare();

    match mode {
        Mode::Daemon => daemon::run(),
        Mode::DropBar => dropbar::run(),
        Mode::Quit => {
            let _ = ipc::send(&ipc::window_socket(), "close");
            let _ = ipc::send(&ipc::settings_socket(), "close");
            let _ = ipc::send(&ipc::daemon_socket(), "quit");
        }
        Mode::Settings => {
            // One settings window, as Mac apps have: bring an open one to the front.
            let show = format!("show\n{}", shortcut_for.as_deref().unwrap_or_default());
            if cfg!(target_os = "macos") && ipc::send(&ipc::settings_socket(), &show).is_ok() {
                return;
            }
            if let Err(e) = settings_ui::run(None, shortcut_for) {
                eprintln!("settings window failed: {e}");
            }
        }
        Mode::Screenshot(path) => {
            let result = if screenshot_settings {
                settings_ui::run(Some(path), shortcut_for)
            } else if screenshot_bar {
                dropbar::picture(path)
            } else {
                launcher::run(launcher::Start::Picture(path))
            };
            if let Err(e) = result {
                eprintln!("screenshot failed: {e}");
                std::process::exit(1);
            }
        }
        Mode::Toggle => {
            // A window is already open: close it (this is the toggle).
            if ipc::send(&ipc::window_socket(), "toggle").is_ok() {
                return;
            }
            daemon::ensure_running();
            open_launcher(launcher::Start::Home);
        }
        Mode::Run(item) => run_item(item),
    }
}

/// The word after option number `i`.
fn value(args: &[String], i: usize, what: &str) -> String {
    args.get(i + 1).cloned().unwrap_or_else(|| {
        eprintln!("{} needs {what}", args[i]);
        std::process::exit(2);
    })
}

fn open_launcher(start: launcher::Start) {
    if let Err(e) = launcher::run(start) {
        eprintln!("launcher failed: {e}");
        std::process::exit(1);
    }
}

/// What a shortcut does: open the item, with the launcher only when it is needed.
fn run_item(item: String) {
    // An open launcher does it itself, and shows what it did.
    if ipc::send(&ipc::window_socket(), &format!("open\n{item}")).is_ok() {
        return;
    }
    let start = match items::run_directly(&item) {
        Ok(true) => return,
        Ok(false) => launcher::Start::Item(item),
        Err(problem) => launcher::Start::Problem(problem),
    };
    daemon::ensure_running();
    open_launcher(start);
}
