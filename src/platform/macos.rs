//! macOS integration: `open`, AppleScript, LaunchAgents and .app bundles.

use super::{run_ok, run_output, self_exe, spawn_detached};
use crate::apps::App;
use crate::screens::{self, Screen};
use eframe::egui::{Pos2, Rect, Vec2};
use objc2_app_kit::{NSEvent, NSScreen};
use std::path::{Path, PathBuf};

pub fn prepare() {}

/// Run AppleScript with values passed as arguments, never pasted into the script.
fn applescript(lines: &[&str], args: &[&str]) -> bool {
    let mut v = vec!["-e", "on run argv"];
    for l in lines {
        v.extend(["-e", l]);
    }
    v.extend(["-e", "end run"]);
    v.extend(args);
    run_ok("osascript", &v)
}

pub fn open(target: &str) -> Result<(), String> {
    if target.starts_with('-') {
        return Err("This link cannot be opened.".into());
    }
    spawn_detached("open", &[target.to_string()]).map_err(|e| e.to_string())
}

/// The connected screens in points, with y growing downwards from the main screen's top.
pub fn screens() -> Vec<Screen> {
    let Some(main_thread) = objc2::MainThreadMarker::new() else { return Vec::new() };
    let mut out: Vec<Screen> = Vec::new();
    let mut main_h = 0.0;
    // The first screen is always the one with the menu bar.
    for s in NSScreen::screens(main_thread).iter() {
        let f = s.frame();
        if out.is_empty() {
            main_h = f.size.height;
        }
        let label = s.localizedName().to_string();
        let same = out.iter().filter(|o| o.label == label).count();
        let id = if same == 0 { label.clone() } else { format!("{label} ({})", same + 1) };
        let corner = Pos2::new(f.origin.x as f32, (main_h - f.origin.y - f.size.height) as f32);
        let rect = Rect::from_min_size(corner, Vec2::new(f.size.width as f32, f.size.height as f32));
        out.push(Screen { id, label, rect, unit: 1.0, main: out.is_empty() });
    }
    out
}

/// The screen with the mouse pointer.
pub fn screen_in_use(screens: &[Screen]) -> Option<usize> {
    let main_h = screens.iter().find(|s| s.main)?.rect.height();
    let p = NSEvent::mouseLocation();
    screens::containing(screens, Pos2::new(p.x as f32, main_h - p.y as f32))
}

pub fn reveal(path: &Path) -> Result<(), String> {
    spawn_detached("open", &["-R".into(), path.to_string_lossy().to_string()]).map_err(|e| e.to_string())
}

pub fn system_prefers_dark() -> bool {
    // The key only exists while dark mode is on.
    run_output("defaults", &["read", "-g", "AppleInterfaceStyle"]).is_some_and(|s| s.contains("Dark"))
}

pub fn notify(title: &str, body: &str) {
    applescript(&["display notification (item 2 of argv) with title (item 1 of argv)"], &[title, body]);
}

pub fn power(what: super::Power) -> Result<(), String> {
    let ok = match what {
        super::Power::Restart => applescript(&["tell application \"System Events\" to restart"], &[]),
        super::Power::Off => applescript(&["tell application \"System Events\" to shut down"], &[]),
        super::Power::Sleep => run_ok("pmset", &["sleepnow"]),
        super::Power::Hibernate => return Err("macOS decides itself when to hibernate. Use Sleep instead.".into()),
    };
    if ok {
        Ok(())
    } else {
        Err("macOS refused. Allow ForgeBar under Privacy & Security > Automation.".into())
    }
}

/// Press Cmd+V in the app that has focus now (needs the Accessibility permission).
pub fn simulate_paste() -> bool {
    applescript(&["tell application \"System Events\" to keystroke \"v\" using command down"], &[])
}

pub fn gnome_available() -> bool {
    false
}

pub fn gnome_shortcut_installed() -> bool {
    false
}

pub fn install_gnome_shortcut() -> Result<(), String> {
    Err("This is only needed on GNOME.".into())
}

pub fn remove_gnome_shortcut() -> Result<(), String> {
    Err("This is only needed on GNOME.".into())
}

const AGENT: &str = "com.rezalabshq.forgebar";

fn agent_file() -> PathBuf {
    crate::store::home_dir().join("Library/LaunchAgents").join(format!("{AGENT}.plist"))
}

pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
    let file = agent_file();
    if !enabled {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut d = plist::Dictionary::new();
    d.insert("Label".into(), AGENT.into());
    d.insert("ProgramArguments".into(), plist::Value::Array(vec![self_exe().into(), "--daemon".into()]));
    d.insert("RunAtLoad".into(), true.into());
    plist::Value::Dictionary(d).to_file_xml(&file).map_err(|e| e.to_string())
}

pub fn launch_at_login_enabled() -> bool {
    agent_file().exists()
}

pub fn install_menu_entry() -> Result<PathBuf, String> {
    Err("on macOS, move ForgeBar.app to your Applications folder instead".into())
}

const PANE: &str = "x-apple.systempreferences:";

/// (title, panel id, icon, keywords)
pub fn settings_panels() -> Vec<(&'static str, &'static str, &'static str, &'static [&'static str])> {
    vec![
        ("Wi-Fi", "com.apple.wifi-settings-extension", "wifi", &["wireless", "network"]),
        ("Network", "com.apple.Network-Settings.extension", "network", &["ethernet", "vpn", "proxy"]),
        ("Bluetooth", "com.apple.BluetoothSettings", "bluetooth", &["devices"]),
        ("Displays", "com.apple.Displays-Settings.extension", "monitor", &["screen", "resolution", "night shift"]),
        ("Sound", "com.apple.Sound-Settings.extension", "volume-2", &["audio", "volume", "microphone"]),
        ("Battery", "com.apple.Battery-Settings.extension", "battery-charging", &["power", "energy"]),
        ("Appearance", "com.apple.Appearance-Settings.extension", "palette", &["dark mode", "theme"]),
        ("Wallpaper", "com.apple.Wallpaper-Settings.extension", "palette", &["background"]),
        ("Desktop & Dock", "com.apple.Desktop-Settings.extension", "app-window", &["dock", "mission control"]),
        ("Notifications", "com.apple.Notifications-Settings.extension", "bell", &["alerts"]),
        ("Keyboard", "com.apple.Keyboard-Settings.extension", "keyboard", &["shortcuts", "input sources"]),
        ("Mouse", "com.apple.Mouse-Settings.extension", "mouse", &["pointer", "scroll"]),
        ("Trackpad", "com.apple.Trackpad-Settings.extension", "mouse", &["gestures"]),
        ("Printers & Scanners", "com.apple.Print-Scan-Settings.extension", "printer", &["printing"]),
        ("Accessibility", "com.apple.Accessibility-Settings.extension", "accessibility", &["zoom", "voiceover"]),
        ("Privacy & Security", "com.apple.settings.PrivacySecurity.extension", "shield", &["location", "camera"]),
        ("Users & Groups", "com.apple.Users-Groups-Settings.extension", "user", &["accounts", "password"]),
        ("Date & Time", "com.apple.Date-Time-Settings.extension", "clock", &["time zone"]),
        ("Language & Region", "com.apple.Localization-Settings.extension", "globe", &["locale", "formats"]),
        ("Software Update", "com.apple.Software-Update-Settings.extension", "download", &["upgrade"]),
    ]
}

pub fn open_settings_panel(panel: &str) -> Result<(), String> {
    open(&format!("{PANE}{panel}"))
}

pub fn icon_theme() -> Option<String> {
    None
}

pub fn icon_roots() -> Vec<PathBuf> {
    Vec::new()
}

pub fn data_base() -> PathBuf {
    crate::store::home_dir().join("Library/Application Support")
}

pub fn config_base() -> PathBuf {
    data_base()
}

pub fn cache_base() -> PathBuf {
    crate::store::home_dir().join("Library/Caches")
}

pub fn runtime_dir() -> Option<PathBuf> {
    None
}

pub fn trash(p: &Path) -> bool {
    applescript(&["tell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)"], &[&p.to_string_lossy()])
}

/// Password managers mark secrets with the types from nspasteboard.org.
pub fn clipboard_is_secret() -> bool {
    let types = objc2_app_kit::NSPasteboard::generalPasteboard().types();
    types.is_some_and(|types| types.iter().any(|t| matches!(t.to_string().as_str(), "org.nspasteboard.ConcealedType" | "org.nspasteboard.TransientType")))
}

fn find_bundles(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for p in rd.flatten().map(|e| e.path()) {
        if p.extension().is_some_and(|e| e == "app") {
            out.push(p);
        } else if depth > 0 && p.is_dir() {
            find_bundles(&p, depth - 1, out);
        }
    }
}

pub fn load_apps() -> Vec<App> {
    let mut bundles = vec![PathBuf::from("/System/Library/CoreServices/Finder.app")];
    for dir in [PathBuf::from("/Applications"), PathBuf::from("/System/Applications"), crate::store::home_dir().join("Applications")] {
        find_bundles(&dir, 1, &mut bundles);
    }
    bundles.iter().filter_map(|p| bundle_app(p)).collect()
}

fn bundle_app(path: &Path) -> Option<App> {
    let name = path.file_stem()?.to_string_lossy().to_string();
    let info = plist::Value::from_file(path.join("Contents/Info.plist")).ok();
    let get = |key: &str| info.as_ref()?.as_dictionary()?.get(key)?.as_string().map(str::to_string);
    let id = get("CFBundleIdentifier").unwrap_or_else(|| path.to_string_lossy().to_string());
    if id == AGENT {
        return None;
    }
    let icon = get("CFBundleIconFile")
        .map(|i| if i.ends_with(".icns") { i } else { format!("{i}.icns") })
        .map(|i| path.join("Contents/Resources").join(i))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| name.clone());
    Some(App { id, name, generic_name: String::new(), exec: String::new(), icon, terminal: false, keywords: Vec::new(), path: path.to_path_buf() })
}

pub fn launch(app: &App) -> Result<(), String> {
    spawn_detached("open", &["-a".into(), app.path.to_string_lossy().to_string()]).map_err(|e| format!("Could not start {}: {e}", app.name))
}
