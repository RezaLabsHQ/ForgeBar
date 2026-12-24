//! File Search: an index of file paths under the chosen folders, refreshed by the
//! background helper and searched by name.

use std::path::{Path, PathBuf};

pub const MOST_RESULTS: usize = 60;
const MAX_ENTRIES: usize = 400_000;
const SKIP_DIRS: &[&str] = &["node_modules", "target", "__pycache__", ".git", ".cache", ".venv", "venv", ".npm", ".cargo", ".rustup", ".local/share/Trash", ".var", "snap"];

fn cache_file() -> PathBuf {
    crate::store::cache_dir().join("files.idx")
}

pub fn build_index(roots: &[PathBuf], include_hidden: bool) -> Vec<String> {
    let mut out = Vec::new();
    for root in roots {
        walk(root, root, 0, include_hidden, &mut out);
        if out.len() >= MAX_ENTRIES {
            break;
        }
    }
    out
}

fn walk(root: &Path, dir: &Path, depth: usize, hidden: bool, out: &mut Vec<String>) {
    if depth > 14 || out.len() >= MAX_ENTRIES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !hidden && name.starts_with('.') {
            continue;
        }
        let path = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            let rel = path.strip_prefix(root).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            if SKIP_DIRS.iter().any(|s| *s == name || *s == rel) || crate::platform::keep_out_of_index(&path) {
                continue;
            }
            out.push(format!("{}/", path.to_string_lossy()));
            walk(root, &path, depth + 1, hidden, out);
        } else {
            out.push(path.to_string_lossy().to_string());
        }
        if out.len() >= MAX_ENTRIES {
            return;
        }
    }
}

pub fn save_cache(paths: &[String]) {
    let tmp = cache_file().with_extension("tmp");
    if crate::store::write_private(&tmp, paths.join("\n").as_bytes()).is_ok() {
        let _ = std::fs::rename(tmp, cache_file());
    }
}

pub fn load_cache() -> Option<Vec<String>> {
    let text = std::fs::read_to_string(cache_file()).ok()?;
    Some(text.lines().filter(|l| !l.is_empty()).map(|l| l.to_string()).collect())
}

fn file_name(entry: &str) -> &str {
    let path = entry.trim_end_matches('/');
    path.rsplit(std::path::is_separator).next().unwrap_or(path)
}

/// Paths whose name holds every word typed. Whole names lead, then names that start with it.
pub fn search(index: &[String], query: &str, limit: usize) -> Vec<String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(u8, usize, &String)> = Vec::new();
    for entry in index {
        let lname = file_name(entry).to_lowercase();
        if !words.iter().all(|w| lname.contains(w)) {
            continue;
        }
        let stem = lname.rsplit_once('.').map(|(s, _)| s).unwrap_or(lname.as_str());
        let rank = if lname == q || stem == q {
            0
        } else if lname.starts_with(&q) {
            1
        } else if lname.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(words[0])) {
            2
        } else {
            3
        };
        scored.push((rank, entry.len(), entry));
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|(_, _, e)| e.trim_end_matches('/').to_string()).collect()
}

pub fn display_path(p: &Path) -> String {
    let home = crate::store::home_dir();
    match p.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.to_string_lossy()),
        Err(_) => p.to_string_lossy().to_string(),
    }
}

pub fn trash(p: &Path) -> Result<(), String> {
    if crate::platform::trash(p) {
        Ok(())
    } else {
        Err("Could not move the file to the Trash.".into())
    }
}
