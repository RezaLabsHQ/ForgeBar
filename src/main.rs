//! ForgeBar — a keyboard launcher for Linux, Windows and macOS by RezaLabsHQ.
//!
//! Process model:
//! * `forgebar --daemon`  background helper: clipboard history, Alt+Space under X11,
//!   file index, clipboard ownership for copy/paste actions.
//! * `forgebar` / `forgebar --toggle`  opens the launcher window, or closes it if open.
//! * `forgebar --settings`  the settings window.
//! * `forgebar --screenshot out.png`  draws ~120 frames, saves a PNG and exits.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod ai;
mod apps;
mod calc;
mod bookmarks;
mod clipboard;
mod daemon;
mod emoji;
mod files;
mod icons;
mod ipc;
mod items;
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

use std::path::PathBuf;

pub const APP_NAME: &str = "ForgeBar";
pub const APP_ID: &str = "forgebar";
pub const PUBLISHER: &str = "RezaLabsHQ";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

enum Mode {
    Toggle,
    Daemon,
    Settings,
    Screenshot(PathBuf),
    Quit,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = Mode::Toggle;
    let mut screenshot_settings = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--daemon" => mode = Mode::Daemon,
            "--settings" => mode = Mode::Settings,
            "--toggle" | "--show" => mode = Mode::Toggle,
            "--quit" => mode = Mode::Quit,
            "--screenshot-settings" => screenshot_settings = true,
            "--screenshot" => {
                if let Some(p) = args.get(i + 1) {
                    mode = Mode::Screenshot(PathBuf::from(p));
                    i += 1;
                } else {
                    eprintln!("--screenshot needs a file name");
                    std::process::exit(2);
                }
            }
            "--version" | "-V" => {
                println!("{APP_NAME} {VERSION} by {PUBLISHER}");
                return;
            }
            "--help" | "-h" => {
                println!(
                    "{APP_NAME} {VERSION} by {PUBLISHER}\n\n\
                     Usage: forgebar [--toggle | --daemon | --settings | --quit | --screenshot FILE.png]\n\n\
                     Bind `forgebar --toggle` to Alt+Space (Settings can do this for GNOME)."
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
        Mode::Quit => {
            let _ = ipc::send(&ipc::window_socket(), "close");
            let _ = ipc::send(&ipc::settings_socket(), "close");
            let _ = ipc::send(&ipc::daemon_socket(), "quit");
        }
        Mode::Settings => {
            // One settings window, as Mac apps have: bring an open one to the front.
            if cfg!(target_os = "macos") && ipc::send(&ipc::settings_socket(), "show").is_ok() {
                return;
            }
            if let Err(e) = settings_ui::run(None) {
                eprintln!("settings window failed: {e}");
            }
        }
        Mode::Screenshot(path) => {
            let result = if screenshot_settings {
                settings_ui::run(Some(path))
            } else {
                launcher::run(Some(path))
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
            if let Err(e) = launcher::run(None) {
                eprintln!("launcher failed: {e}");
                std::process::exit(1);
            }
        }
    }
}
