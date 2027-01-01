//! Everything that differs between Linux, Windows and macOS sits behind this module.
//! Each system file offers the same functions, so the rest of the app never checks
//! which system it runs on.

use std::path::PathBuf;
use std::process::{Command, Stdio};

pub mod glass;

#[cfg(not(any(windows, target_os = "macos")))]
#[path = "linux_apps.rs"]
mod apps;
#[cfg_attr(not(any(windows, target_os = "macos")), path = "linux_arrange.rs")]
#[cfg_attr(target_os = "macos", path = "macos_arrange.rs")]
#[cfg_attr(windows, path = "windows_arrange.rs")]
mod arrange;
#[cfg(not(any(windows, target_os = "macos")))]
#[path = "linux_keys.rs"]
mod keys;
#[cfg(not(any(windows, target_os = "macos")))]
#[path = "linux.rs"]
mod imp;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod imp;
#[cfg(windows)]
#[path = "windows.rs"]
mod imp;

#[cfg(not(any(windows, target_os = "macos")))]
pub use apps::{launch, load_apps};
#[cfg(not(any(windows, target_os = "macos")))]
pub use keys::listen_for_keys;
pub use arrange::{allow_arranging, arranging, window_mover};
pub use imp::*;

/// Something people can allow ForgeBar in the system's settings.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct Permission {
    pub name: &'static str,
    /// What it is for.
    pub help: &'static str,
    pub given: bool,
    /// Opens the place where it can be allowed.
    pub ask: fn(),
}

/// Ways to end or pause the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Restart,
    Off,
    Sleep,
    Hibernate,
}

/// Find a program in PATH (on Windows also with ".exe").
pub fn which(program: &str) -> Option<PathBuf> {
    if program.contains(std::path::is_separator) {
        let p = PathBuf::from(program);
        return if p.is_file() { Some(p) } else { None };
    }
    let path = std::env::var_os("PATH")?;
    // Only absolute PATH entries: a relative one would run files from the current folder.
    std::env::split_paths(&path).filter(|d| d.is_absolute()).find_map(|d| {
        let exact = d.join(program);
        if cfg!(windows) {
            Some(d.join(format!("{program}.exe"))).filter(|p| p.is_file()).or_else(|| Some(exact).filter(|p| p.is_file()))
        } else {
            Some(exact).filter(|p| p.is_file())
        }
    })
}

/// A command that never opens a console window on Windows.
pub fn quiet_command(program: &str) -> Command {
    let mut cmd = Command::new(which(program).unwrap_or_else(|| PathBuf::from(program)));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.stdin(Stdio::null());
    cmd
}

/// Start a program that keeps running after ForgeBar exits.
pub fn spawn_detached(program: &str, args: &[String]) -> std::io::Result<()> {
    let mut cmd = quiet_command(program);
    cmd.args(args).stdout(Stdio::null()).stderr(Stdio::null()).current_dir(crate::store::home_dir());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn()?;
    // Reap it if we are still alive when it exits (the daemon lives long).
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Run a command and wait for it; true when it exits successfully.
pub fn run_ok(program: &str, args: &[&str]) -> bool {
    if which(program).is_none() {
        return false;
    }
    quiet_command(program).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

pub fn run_output(program: &str, args: &[&str]) -> Option<String> {
    which(program)?;
    let out = quiet_command(program).args(args).stderr(Stdio::null()).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        None
    }
}

pub fn self_exe() -> String {
    std::env::current_exe().ok().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| "forgebar".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_curl_and_runs_it() {
        // curl ships with Windows 10+, macOS and every desktop Linux; ForgeBar relies on it.
        assert!(which("curl").is_some());
        assert!(run_output("curl", &["--version"]).is_some_and(|o| o.starts_with("curl")));
        assert!(which("forgebar-no-such-program").is_none());
    }

    #[test]
    fn system_folders_are_absolute() {
        for dir in [data_base(), config_base(), cache_base(), crate::store::home_dir()] {
            assert!(dir.is_absolute(), "{dir:?}");
        }
    }

    #[test]
    fn app_and_settings_lists_load() {
        // Must not panic on any machine, whatever is installed.
        for app in load_apps() {
            assert!(!app.name.is_empty());
        }
        assert!(!settings_panels().is_empty());
    }
}
