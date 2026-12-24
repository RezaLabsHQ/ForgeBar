//! Installed applications from XDG .desktop files.

use crate::apps::App;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub fn data_dirs() -> Vec<PathBuf> {
    let home = crate::store::home_dir();
    let mut dirs = vec![std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"))];
    dirs.push(home.join(".local/share/flatpak/exports/share"));
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share"));
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for d in sys.split(':').filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d));
    }
    dirs.push(PathBuf::from("/var/lib/snapd/desktop"));
    let mut seen = HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

fn current_desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect()
}

fn walk_desktop_files(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            walk_desktop_files(&p, &format!("{prefix}{name}-"), out);
        } else if name.ends_with(".desktop") {
            out.push((format!("{prefix}{name}"), p));
        }
    }
}

fn parse(id: &str, path: &Path, desktops: &[String]) -> Option<App> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut kv: HashMap<String, String> = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            kv.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
        }
    }
    let get = |k: &str| kv.get(k).cloned().unwrap_or_default();
    if get("Type") != "Application" || get("NoDisplay") == "true" || get("Hidden") == "true" {
        return None;
    }
    let only: Vec<String> = get("OnlyShowIn").split(';').filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect();
    if !only.is_empty() && !only.iter().any(|d| desktops.contains(d)) {
        return None;
    }
    let not: Vec<String> = get("NotShowIn").split(';').filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect();
    if not.iter().any(|d| desktops.contains(d)) {
        return None;
    }
    let try_exec = get("TryExec");
    if !try_exec.is_empty() && super::which(&try_exec).is_none() {
        return None;
    }
    let name = get("Name");
    let exec = get("Exec");
    if name.is_empty() || exec.is_empty() {
        return None;
    }
    Some(App {
        id: id.to_string(),
        name,
        generic_name: get("GenericName"),
        exec,
        icon: get("Icon"),
        terminal: get("Terminal") == "true",
        keywords: get("Keywords").split(';').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect(),
        path: path.to_path_buf(),
    })
}

pub fn load_apps() -> Vec<App> {
    let desktops = current_desktops();
    let mut seen: HashSet<String> = HashSet::new();
    let mut apps = Vec::new();
    for d in data_dirs() {
        let mut files = Vec::new();
        walk_desktop_files(&d.join("applications"), "", &mut files);
        for (id, path) in files {
            // Earlier directories win (user overrides system), even when hidden.
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(app) = parse(&id, &path, &desktops) {
                if app.id != "forgebar.desktop" {
                    apps.push(app);
                }
            }
        }
    }
    apps
}

/// Split an Exec line into arguments and drop the field codes.
pub fn exec_args(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut has = false;
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            '\\' if quoted => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            ' ' | '\t' if !quoted => {
                if has || !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            _ => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        args.push(cur);
    }
    args.into_iter()
        .filter_map(|a| {
            if a.len() == 2 && a.starts_with('%') {
                return if a == "%%" { Some("%".into()) } else { None };
            }
            Some(a.replace("%%", "%"))
        })
        .collect()
}

fn terminal_prefix() -> Option<Vec<String>> {
    for (t, flag) in [
        ("x-terminal-emulator", "-e"),
        ("ptyxis", "--"),
        ("kgx", "--"),
        ("gnome-terminal", "--"),
        ("konsole", "-e"),
        ("xfce4-terminal", "-x"),
        ("alacritty", "-e"),
        ("kitty", "--"),
        ("foot", "--"),
        ("xterm", "-e"),
    ] {
        if super::which(t).is_some() {
            return Some(vec![t.to_string(), flag.to_string()]);
        }
    }
    None
}

pub fn launch(app: &App) -> Result<(), String> {
    if !app.terminal {
        if super::which("gio").is_some() {
            return super::spawn_detached("gio", &["launch".into(), app.path.to_string_lossy().to_string()]).map_err(|e| e.to_string());
        }
        if super::which("gtk-launch").is_some() {
            let id = app.id.trim_end_matches(".desktop").to_string();
            return super::spawn_detached("gtk-launch", &[id]).map_err(|e| e.to_string());
        }
    }
    let mut args = exec_args(&app.exec);
    if app.terminal {
        if let Some(mut pre) = terminal_prefix() {
            pre.extend(args);
            args = pre;
        }
    }
    if args.is_empty() {
        return Err("This app has no command to run.".into());
    }
    let prog = args.remove(0);
    super::spawn_detached(&prog, &args).map_err(|e| format!("Could not start {}: {e}", app.name))
}
