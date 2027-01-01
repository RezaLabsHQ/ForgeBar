//! macOS integration: `open`, AppleScript, LaunchAgents and .app bundles.

use super::{run_ok, run_output, self_exe, spawn_detached};
use crate::apps::App;
use crate::screens::{self, Screen};
use eframe::egui::{Pos2, Rect, Vec2};
use objc2::rc::Retained;
use objc2_app_kit::{NSAppearance, NSApplication, NSEvent, NSScreen, NSView, NSVisualEffectView, NSWindowCollectionBehavior, NSWindowOrderingMode, NSWorkspace};
use objc2_foundation::{ns_string, NSObjectNSKeyValueCoding};
use std::path::{Path, PathBuf};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub fn prepare() {}

fn app() -> Option<Retained<NSApplication>> {
    objc2::MainThreadMarker::new().map(NSApplication::sharedApplication)
}

/// Vibrancy is added inside the view we draw into, and macOS shows a view's children in
/// front of its own drawing, so the blur would cover everything. Move it next to that
/// view, behind it. When that is not possible the blur is taken away again.
pub fn put_blur_behind() -> bool {
    let Some(app) = app() else { return false };
    let is_blur = |v: &Retained<NSView>| v.downcast_ref::<NSVisualEffectView>().is_some();
    let found = app.windows().iter().filter_map(|w| w.contentView()).find_map(|v| Some((v.subviews().iter().find(is_blur)?, v)));
    let Some((blur, view)) = found else { return false };
    blur.removeFromSuperview();
    let Some(frame) = view.valueForKey(ns_string!("superview")).and_then(|v| v.downcast::<NSView>().ok()) else { return false };
    blur.setFrame(view.frame());
    frame.addSubview_positioned_relativeTo(&blur, NSWindowOrderingMode::Below, Some(&view));
    true
}

/// Open the launcher on the desktop in use, also on top of an app in full screen.
pub fn show_on_every_space() {
    for window in app().iter().flat_map(|a| a.windows()) {
        window.setCollectionBehavior(NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenAuxiliary);
    }
}

/// Show this process's windows again, also when hidden or in the Dock. Works from any
/// thread. egui cannot do this: it rests while its window is not visible.
pub fn bring_to_front() {
    dispatch2::DispatchQueue::main().exec_async(|| {
        let Some(app) = app() else { return };
        app.unhide(None);
        for window in app.windows().iter().filter(|w| w.isMiniaturized()) {
            window.deminiaturize(None);
        }
        #[allow(deprecated)] // Its successor needs macOS 14.
        app.activateIgnoringOtherApps(true);
    });
}

/// Draw the glass, window buttons and menus light or dark, to go with the chosen theme.
pub fn follow_theme(dark: bool) {
    let name = if dark { ns_string!("NSAppearanceNameDarkAqua") } else { ns_string!("NSAppearanceNameAqua") };
    if let Some(app) = app() {
        app.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    }
}

/// The helper's icon in the menu bar. It stays there as long as this value lives.
pub struct MenuBar {
    icon: Option<TrayIcon>,
    active: bool,
}

impl MenuBar {
    /// Needs a running event loop on the main thread.
    pub fn new() -> MenuBar {
        let icon = menu_bar_icon().map_err(|e| eprintln!("ForgeBar has no menu bar icon: {e}")).ok();
        // Counts as active until seen otherwise, so starting up never opens the launcher.
        MenuBar { icon, active: true }
    }

    /// Say under the pointer which keys open ForgeBar.
    pub fn show_keys(&self, keys: Option<crate::hotkey::Combo>) {
        let text = keys.map_or(crate::APP_NAME.to_string(), |k| format!("{} ({})", crate::APP_NAME, k.text()));
        if let Some(icon) = &self.icon {
            let _ = icon.set_tooltip(Some(text));
        }
    }

    /// Opening ForgeBar.app while the helper runs starts nothing new: macOS only makes the
    /// helper the active app, which never happens otherwise. Show the launcher then.
    pub fn check_reopened(&mut self) {
        let active = app().is_some_and(|a| a.isActive());
        if active && !self.active {
            start_self("--toggle");
        }
        self.active = active;
    }
}

fn start_self(arg: &str) {
    let _ = spawn_detached(&self_exe(), &[arg.to_string()]);
}

fn menu_bar_icon() -> Result<TrayIcon, String> {
    let menu = Menu::new();
    let line = PredefinedMenuItem::separator();
    let [open, settings, quit] = [("--toggle", "Open ForgeBar"), ("--settings", "Settings…"), ("--quit", "Quit ForgeBar")].map(|(id, text)| MenuItem::with_id(id, text, true, None));
    menu.append_items(&[&open, &settings, &line, &quit]).map_err(|e| e.to_string())?;
    // Each item is named after the argument it starts ForgeBar with.
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(|e: MenuEvent| start_self(e.id().as_ref()))));
    let picture = crate::logo::menu_bar_icon(36);
    let icon = Icon::from_rgba(picture.rgba, picture.width, picture.height).map_err(|e| e.to_string())?;
    // A template: macOS colours it to match the menu bar.
    TrayIconBuilder::new().with_menu(Box::new(menu)).with_icon_templated(icon).build().map_err(|e| e.to_string())
}

/// The words for running AppleScript with values passed as arguments, never pasted into the
/// script.
fn script_words<'a>(lines: &[&'a str], args: &[&'a str]) -> Vec<&'a str> {
    let mut v = vec!["-e", "on run argv"];
    for l in lines {
        v.extend(["-e", l]);
    }
    v.extend(["-e", "end run"]);
    v.extend(args);
    v
}

/// Run AppleScript. True when it worked.
pub fn applescript(lines: &[&str], args: &[&str]) -> bool {
    run_ok("osascript", &script_words(lines, args))
}

/// Run AppleScript and return what it says.
pub fn applescript_output(lines: &[&str], args: &[&str]) -> Option<String> {
    run_output("osascript", &script_words(lines, args))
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

/// Only needed where the window library does not report Command.
pub fn system_key_held() -> bool {
    false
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

/// Room the system's window buttons take from the top of the settings window.
pub const WINDOW_BUTTONS_H: f32 = 28.0;

/// How long to wait before a lost focus closes the launcher: macOS needs a moment to say
/// which app is in front now.
pub const LEAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(150);

/// Whether the system is showing a permission question.
pub fn system_is_asking() -> bool {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication().and_then(|a| a.bundleIdentifier());
    front.is_some_and(|id| id.to_string() == "com.apple.UserNotificationCenter")
}

/// Folders File Search leaves out. Data that belongs to apps, because reading it finds
/// nothing useful and makes macOS ask for access to Photos, Music and other apps. And the
/// folders macOS asks about one by one, until a single permission covers them all. A folder
/// that was added in the settings is always read: that is a request of its own.
pub fn keep_out_of_index(dir: &Path) -> bool {
    belongs_to_apps(dir) || (is_guarded(dir) && !reads_every_folder())
}

fn in_home(dir: &Path, folders: &[&str]) -> bool {
    dir.strip_prefix(crate::store::home_dir()).is_ok_and(|p| folders.iter().any(|f| p == Path::new(f)))
}

fn belongs_to_apps(dir: &Path) -> bool {
    let library = dir.extension().is_some_and(|e| ["photoslibrary", "musiclibrary", "tvlibrary"].iter().any(|l| e == *l));
    library || in_home(dir, &["Library", "Music/Music", "Music/iTunes", "Movies/TV"])
}

/// Each of these has a permission of its own.
fn is_guarded(dir: &Path) -> bool {
    in_home(dir, &["Desktop", "Documents", "Downloads"])
}

/// Whether ForgeBar has Full Disk Access. macOS has no question for it, but only programs
/// that have it can open this file. Trying to never shows a prompt.
pub fn reads_every_folder() -> bool {
    std::fs::File::open(crate::store::home_dir().join("Library/Application Support/com.apple.TCC/TCC.db")).is_ok()
}

/// What can be allowed in System Settings, and what it is for.
pub fn permissions() -> Vec<super::Permission> {
    let disk = super::Permission {
        name: "Full Disk Access",
        help: "Lets File Search look in Desktop, Documents and Downloads. One switch for all folders. macOS may reopen ForgeBar after it",
        given: reads_every_folder(),
        ask: || drop(open("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")),
    };
    let apps = super::Permission {
        name: "Accessibility",
        help: "Lets ForgeBar paste into the app you use and move its windows",
        given: super::arranging() == crate::arrange::Support::Full,
        ask: super::allow_arranging,
    };
    vec![disk, apps]
}

pub const PASTE_HELP: &str = "Press ⌘V to paste. For automatic paste, allow ForgeBar under Privacy & Security > Accessibility.";

/// Press Cmd+V in the app that has focus now (needs the Accessibility permission).
pub fn simulate_paste() -> bool {
    applescript(&["tell application \"System Events\" to keystroke \"v\" using command down"], &[])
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

/// Password managers mark secrets with the types from nspasteboard.org; the last one is from
/// older versions of 1Password.
const SECRET_TYPES: [&str; 4] = ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType", "com.agilebits.onepassword"];

/// Whether the current clipboard carries such a mark.
pub fn clipboard_is_secret() -> Option<bool> {
    let types = objc2_app_kit::NSPasteboard::generalPasteboard().types()?;
    Some(types.iter().any(|t| SECRET_TYPES.contains(&t.to_string().as_str())))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_search_leaves_app_data_out() {
        let home = crate::store::home_dir();
        for dir in ["Library", "Music/Music", "Pictures/Photos Library.photoslibrary"] {
            assert!(keep_out_of_index(&home.join(dir)), "{dir}");
        }
        for dir in ["Documents/Library", "Pictures", "Music", "Projects/Documents"] {
            assert!(!keep_out_of_index(&home.join(dir)), "{dir}");
        }
    }

    #[test]
    fn folders_macos_asks_about_wait_for_the_one_permission() {
        for dir in ["Desktop", "Documents", "Downloads"] {
            assert_eq!(keep_out_of_index(&crate::store::home_dir().join(dir)), !reads_every_folder(), "{dir}");
        }
    }
}
