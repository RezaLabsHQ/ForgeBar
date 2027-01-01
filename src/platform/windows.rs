//! Windows integration: the shell, the registry's Run key and Start menu apps.

use super::{quiet_command, run_ok, run_output, self_exe, spawn_detached};
use crate::apps::App;
use crate::screens::{self, Screen};
use eframe::egui::{Pos2, Rect, Vec2};
use std::path::{Path, PathBuf};

pub fn prepare() {}

/// Run PowerShell with values passed as environment variables, never pasted into the script.
fn powershell(script: &str, vars: &[(&str, &str)]) -> Option<String> {
    let mut cmd = quiet_command("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    for (k, v) in vars {
        cmd.env(k, v);
    }
    let out = cmd.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn open(target: &str) -> Result<(), String> {
    opener::open(target).map_err(|e| e.to_string())
}

/// The connected screens in physical pixels.
pub fn screens() -> Vec<Screen> {
    let list = display_info::DisplayInfo::all().unwrap_or_default();
    list.into_iter()
        .filter(|d| d.width > 0 && d.height > 0)
        .map(|d| Screen {
            rect: Rect::from_min_size(Pos2::new(d.x as f32, d.y as f32), Vec2::new(d.width as f32, d.height as f32)),
            unit: if d.scale_factor > 0.0 { d.scale_factor } else { 1.0 },
            main: d.is_primary,
            label: d.friendly_name,
            id: d.name,
        })
        .collect()
}

/// The screen with the mouse pointer.
pub fn screen_in_use(screens: &[Screen]) -> Option<usize> {
    use enigo::Mouse;
    let (x, y) = enigo::Enigo::new(&enigo::Settings::default()).ok()?.location().ok()?;
    screens::containing(screens, Pos2::new(x as f32, y as f32))
}

/// Whether a Windows key is down. The window library does not say.
pub fn system_key_held() -> bool {
    use winsafe::co::VK;
    [VK::LWIN, VK::RWIN].into_iter().any(winsafe::GetAsyncKeyState)
}

pub fn reveal(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer wants /select,"path" unescaped. A Windows path cannot hold a quote.
    let arg = path.to_string_lossy();
    if arg.contains('"') {
        return Err("This path cannot be shown.".into());
    }
    quiet_command("explorer").raw_arg(format!("/select,\"{arg}\"")).spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn system_prefers_dark() -> bool {
    let key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    run_output("reg", &["query", key, "/v", "AppsUseLightTheme"]).is_none_or(|s| !s.contains("0x1"))
}

/// Only used when a paste could not be sent; the text is on the clipboard either way.
pub fn notify(_title: &str, _body: &str) {}

pub fn power(what: super::Power) -> Result<(), String> {
    let ok = match what {
        super::Power::Restart => run_ok("shutdown", &["/r", "/t", "0"]),
        super::Power::Off => run_ok("shutdown", &["/s", "/t", "0"]),
        super::Power::Sleep => run_ok("rundll32", &["powrprof.dll,SetSuspendState", "0,1,0"]),
        super::Power::Hibernate => run_ok("shutdown", &["/h"]),
    };
    if ok {
        Ok(())
    } else {
        Err("Windows refused this action.".into())
    }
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

/// No folder of the person's own needs a permission here.
pub fn reads_every_folder() -> bool {
    true
}

pub fn permissions() -> Vec<super::Permission> {
    Vec::new()
}

pub const PASTE_HELP: &str = "Press Ctrl+V to paste.";

/// Press Ctrl+V in the app that has focus now.
pub fn simulate_paste() -> bool {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let Ok(mut keys) = Enigo::new(&Settings::default()) else { return false };
    if keys.key(Key::Control, Direction::Press).is_err() {
        return false;
    }
    let sent = keys.key(Key::V, Direction::Click).is_ok();
    keys.key(Key::Control, Direction::Release).is_ok() && sent
}

const RUN_KEY: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
    if enabled {
        let cmd = format!("\"{}\" --daemon", self_exe());
        if !run_ok("reg", &["add", RUN_KEY, "/v", crate::APP_NAME, "/t", "REG_SZ", "/d", &cmd, "/f"]) {
            return Err("Windows did not save the startup entry.".into());
        }
    } else if launch_at_login_enabled() && !run_ok("reg", &["delete", RUN_KEY, "/v", crate::APP_NAME, "/f"]) {
        return Err("Windows did not remove the startup entry.".into());
    }
    Ok(())
}

pub fn launch_at_login_enabled() -> bool {
    run_ok("reg", &["query", RUN_KEY, "/v", crate::APP_NAME])
}

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| crate::store::home_dir().join(fallback))
}

/// Put a shortcut in the Start menu.
pub fn install_menu_entry() -> Result<PathBuf, String> {
    let dir = env_dir("APPDATA", "AppData\\Roaming").join("Microsoft\\Windows\\Start Menu\\Programs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let link = dir.join("ForgeBar.lnk");
    let script = "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:FB_LINK); $s.TargetPath = $env:FB_EXE; $s.Arguments = '--toggle'; $s.Save()";
    powershell(script, &[("FB_LINK", &link.to_string_lossy()), ("FB_EXE", &self_exe())]).ok_or("PowerShell could not create the shortcut")?;
    Ok(link)
}

/// (title, panel id, icon, keywords)
pub fn settings_panels() -> Vec<(&'static str, &'static str, &'static str, &'static [&'static str])> {
    vec![
        ("Wi-Fi", "network-wifi", "wifi", &["wireless", "network"]),
        ("Network", "network-status", "network", &["ethernet", "vpn", "proxy"]),
        ("Bluetooth", "bluetooth", "bluetooth", &["devices"]),
        ("Display", "display", "monitor", &["screen", "resolution", "night light"]),
        ("Sound", "sound", "volume-2", &["audio", "volume", "microphone"]),
        ("Power & Battery", "powersleep", "battery-charging", &["battery", "sleep"]),
        ("Multitasking", "multitasking", "layers", &["snap", "virtual desktops"]),
        ("Personalization", "personalization", "palette", &["wallpaper", "theme"]),
        ("Colors", "colors", "palette", &["dark mode", "accent"]),
        ("Installed Apps", "appsfeatures", "app-window", &["uninstall", "programs"]),
        ("Default Apps", "defaultapps", "app-window", &["browser"]),
        ("Startup Apps", "startupapps", "app-window", &["autostart"]),
        ("Notifications", "notifications", "bell", &["do not disturb", "focus"]),
        ("Mouse", "mousetouchpad", "mouse", &["pointer", "scroll"]),
        ("Keyboard", "typing", "keyboard", &["typing"]),
        ("Printers & Scanners", "printers", "printer", &["printing"]),
        ("Accessibility", "easeofaccess", "accessibility", &["magnifier", "narrator", "contrast"]),
        ("Privacy & Security", "privacy", "shield", &["location", "camera"]),
        ("Accounts", "yourinfo", "user", &["users", "password"]),
        ("Date & Time", "dateandtime", "clock", &["clock", "time zone"]),
        ("Language & Region", "regionlanguage", "globe", &["locale", "formats"]),
        ("Storage", "storagesense", "hard-drive", &["disk", "space"]),
        ("Windows Update", "windowsupdate", "download", &["upgrade"]),
        ("About", "about", "info", &["system", "version"]),
    ]
}

pub fn open_settings_panel(panel: &str) -> Result<(), String> {
    open(&format!("ms-settings:{panel}"))
}

pub fn icon_theme() -> Option<String> {
    None
}

pub fn icon_roots() -> Vec<PathBuf> {
    Vec::new()
}

/// Per-user folders; Windows gives other accounts no access to them.
pub fn data_base() -> PathBuf {
    env_dir("LOCALAPPDATA", "AppData\\Local")
}

pub fn config_base() -> PathBuf {
    env_dir("APPDATA", "AppData\\Roaming")
}

pub fn cache_base() -> PathBuf {
    data_base().join("Cache")
}

pub fn runtime_dir() -> Option<PathBuf> {
    None
}

pub fn trash(p: &Path) -> bool {
    let script = "Add-Type -AssemblyName Microsoft.VisualBasic; \
        if (Test-Path -LiteralPath $env:FB_PATH -PathType Container) \
        { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($env:FB_PATH, 'OnlyErrorDialogs', 'SendToRecycleBin') } \
        else { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($env:FB_PATH, 'OnlyErrorDialogs', 'SendToRecycleBin') }";
    powershell(script, &[("FB_PATH", &p.to_string_lossy())]).is_some() && !p.exists()
}

/// Whether a password manager marked the clipboard. The first two formats say so by being
/// there, the third by holding a zero.
pub fn clipboard_is_secret() -> Option<bool> {
    use clipboard_win::{formats::RawData, raw};
    let present = |name: &str| raw::register_format(name).map(|f| f.get()).filter(|f| raw::is_format_avail(*f));
    if ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"].into_iter().any(|name| present(name).is_some()) {
        return Some(true);
    }
    let Some(format) = present("CanIncludeInClipboardHistory") else { return Some(false) };
    let value: Vec<u8> = clipboard_win::get_clipboard(RawData(format)).ok()?;
    Some(value.iter().all(|byte| *byte == 0))
}

fn find_links(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for p in rd.flatten().map(|e| e.path()) {
        if p.is_dir() {
            if depth > 0 {
                find_links(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("url")) {
            out.push(p);
        }
    }
}

const STORE_APPS: &str = "store_apps.json";

/// Store apps have no shortcut file, and listing them takes PowerShell about a second,
/// so the background helper saves the list for the launcher.
pub fn refresh_app_cache() {
    let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; ConvertTo-Json -Compress @(Get-StartApps | Where-Object { $_.AppID -like '*!*' } | Select-Object Name, AppID)";
    let Some(text) = powershell(script, &[]) else { return };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    let field = |x: &serde_json::Value, k: &str| x.get(k).and_then(|s| s.as_str()).map(str::to_string);
    let apps: Vec<(String, String)> = v.as_array().into_iter().flatten().filter_map(|x| Some((field(x, "Name")?, field(x, "AppID")?))).collect();
    crate::store::save(STORE_APPS, &apps);
}

pub fn load_apps() -> Vec<App> {
    let mut links = Vec::new();
    for base in [env_dir("APPDATA", "AppData\\Roaming"), PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into()))] {
        find_links(&base.join("Microsoft\\Windows\\Start Menu\\Programs"), 4, &mut links);
    }
    let mut seen = std::collections::HashSet::new();
    let shortcuts = links.into_iter().filter_map(|p| Some((p.file_stem()?.to_string_lossy().to_string(), p)));
    let store: Vec<(String, String)> = crate::store::load(STORE_APPS);
    let store = store.into_iter().map(|(name, id)| (name, PathBuf::from(format!("shell:AppsFolder\\{id}"))));
    shortcuts
        .chain(store)
        .filter(|(name, _)| name != crate::APP_NAME && seen.insert(name.to_lowercase()))
        .map(|(name, path)| App {
            id: path.to_string_lossy().to_string(),
            icon: name.clone(),
            name,
            generic_name: String::new(),
            exec: String::new(),
            terminal: false,
            keywords: Vec::new(),
            path,
        })
        .collect()
}

pub fn launch(app: &App) -> Result<(), String> {
    let target = app.path.to_string_lossy().to_string();
    if target.starts_with("shell:") {
        return spawn_detached("explorer", &[target]).map_err(|e| e.to_string());
    }
    open(&target).map_err(|e| format!("Could not start {}: {e}", app.name))
}
