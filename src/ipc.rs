//! Local socket messages between ForgeBar processes (Unix sockets, which Windows 10
//! and later has as well). The socket sits in a folder only this user can open.
//! Message = first line is the command, the rest is the payload.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

/// Longest message accepted; clipboard entries stop at 512 KB.
const MAX_MESSAGE: u64 = 8 * 1024 * 1024;

fn runtime_dir() -> PathBuf {
    // Never a shared folder like /tmp: another user could put a fake socket there
    // and receive the copied text.
    crate::platform::runtime_dir().unwrap_or_else(crate::store::cache_dir)
}

pub fn window_socket() -> PathBuf {
    runtime_dir().join("forgebar-window.sock")
}

pub fn settings_socket() -> PathBuf {
    runtime_dir().join("forgebar-settings.sock")
}

pub fn daemon_socket() -> PathBuf {
    runtime_dir().join("forgebar-daemon.sock")
}

pub fn send(path: &Path, msg: &str) -> std::io::Result<String> {
    send_patiently(path, msg, Duration::from_millis(1500))
}

/// Like `send`, for questions whose answer takes up to `patience`.
pub fn send_patiently(path: &Path, msg: &str, patience: Duration) -> std::io::Result<String> {
    let mut s = UnixStream::connect(path)?;
    s.set_read_timeout(Some(patience))?;
    s.set_write_timeout(Some(Duration::from_millis(1500)))?;
    s.write_all(msg.as_bytes())?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut reply = String::new();
    let _ = s.read_to_string(&mut reply);
    Ok(reply)
}

pub fn is_alive(path: &Path) -> bool {
    send(path, "ping").map(|r| r.starts_with("pong")).unwrap_or(false)
}

/// Listen on `path` in a background thread. Fails when another live process owns it.
pub fn listen<F>(path: &Path, handler: F) -> std::io::Result<()>
where
    F: Fn(&str, &str) -> String + Send + 'static,
{
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            return Err(std::io::Error::new(std::io::ErrorKind::AddrInUse, "already running"));
        }
        let _ = std::fs::remove_file(path);
    }
    let listener = UnixListener::bind(path)?;
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let _ = s.set_read_timeout(Some(Duration::from_millis(2000)));
            let _ = s.set_write_timeout(Some(Duration::from_millis(2000)));
            let mut buf = String::new();
            if (&mut s).take(MAX_MESSAGE).read_to_string(&mut buf).is_err() {
                continue;
            }
            let (cmd, payload) = match buf.split_once('\n') {
                Some((c, p)) => (c.trim().to_string(), p.to_string()),
                None => (buf.trim().to_string(), String::new()),
            };
            let reply = if cmd == "ping" { "pong".to_string() } else { handler(&cmd, &payload) };
            let _ = s.write_all(reply.as_bytes());
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip_and_single_owner() {
        // Short path: macOS allows only 104 bytes for a socket.
        let path = std::env::temp_dir().join(format!("fb{}.sock", std::process::id()));
        super::listen(&path, |cmd, payload| format!("{cmd}={payload}")).unwrap();
        assert!(super::is_alive(&path));
        assert_eq!(super::send(&path, "copy\nhéllo\nworld").unwrap(), "copy=héllo\nworld");
        assert!(super::listen(&path, |_, _| String::new()).is_err(), "a second owner must be refused");
        let _ = std::fs::remove_file(&path);
    }
}
