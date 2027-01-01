//! Small JSON storage with a lock file, shared by the launcher, settings window and
//! background helper.

use serde::{de::DeserializeOwned, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn home_dir() -> PathBuf {
    // Never fall back to a shared folder such as /tmp: other users could read it.
    std::env::home_dir().filter(|p| p.is_absolute()).unwrap_or_else(|| {
        eprintln!("ForgeBar needs a home folder and could not find one.");
        std::process::exit(1);
    })
}

/// Create a folder only this user can open. Clipboard history and keys live here.
pub fn private_dir(dir: PathBuf) -> PathBuf {
    let _ = fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    dir
}

/// Write a file only this user can read.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    #[cfg(unix)]
    {
        // `mode` only counts for new files; fix files made by older versions too.
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(bytes)
}

pub fn data_dir() -> PathBuf {
    private_dir(crate::platform::data_base().join(crate::APP_ID))
}

pub fn config_dir() -> PathBuf {
    private_dir(crate::platform::config_base().join(crate::APP_ID))
}

pub fn cache_dir() -> PathBuf {
    private_dir(crate::platform::cache_base().join(crate::APP_ID))
}

fn path_for(name: &str) -> PathBuf {
    if name == "settings.json" {
        config_dir().join(name)
    } else {
        data_dir().join(name)
    }
}

struct Lock {
    file: Option<File>,
}

impl Lock {
    fn take(name: &str) -> Lock {
        let p = path_for(&format!("{name}.lock"));
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(p).ok();
        if let Some(f) = &file {
            let _ = f.lock();
        }
        Lock { file }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(f) = &self.file {
            let _ = f.unlock();
        }
    }
}

fn read<T: DeserializeOwned + Default>(name: &str) -> T {
    match fs::read(path_for(name)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            // Keep a damaged file for rescue; the next save would overwrite it.
            let path = path_for(name);
            let _ = fs::copy(&path, path.with_extension("json.damaged"));
            T::default()
        }),
        Err(_) => T::default(),
    }
}

fn write<T: Serialize>(name: &str, value: &T) {
    let path = path_for(name);
    let tmp = path.with_extension("json.tmp");
    if let Ok(bytes) = serde_json::to_vec_pretty(value) {
        if write_private(&tmp, &bytes).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

/// Delete the copies kept next to a stored value: a damaged file put aside for rescue, and
/// what an interrupted save left behind.
pub fn remove_copies(name: &str) {
    let _lock = Lock::take(name);
    for ending in ["json.damaged", "json.tmp"] {
        let _ = fs::remove_file(path_for(name).with_extension(ending));
    }
}

/// Read a stored value (default when missing or unreadable).
pub fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    let _lock = Lock::take(name);
    read(name)
}

/// Replace a stored value.
pub fn save<T: Serialize>(name: &str, value: &T) {
    let _lock = Lock::take(name);
    write(name, value);
}

/// Read, change and write back under one lock, returning the new value.
pub fn update<T, F>(name: &str, f: F) -> T
where
    T: DeserializeOwned + Serialize + Default + Clone,
    F: FnOnce(&mut T),
{
    let _lock = Lock::take(name);
    let mut value: T = read(name);
    f(&mut value);
    write(name, &value);
    value
}

pub fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn now_i64() -> i64 {
    now_secs() as i64
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(unix)]
    fn private_files_are_closed_to_other_users() {
        use std::os::unix::fs::PermissionsExt;
        let dir = super::private_dir(std::env::temp_dir().join(format!("forgebar-test-{}", std::process::id())));
        let file = dir.join("secret");
        std::fs::write(&file, "old and readable").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        super::write_private(&file, b"new").unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&dir), mode(&file)), (0o700, 0o600));
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
