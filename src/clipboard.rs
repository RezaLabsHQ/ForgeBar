//! What was copied, each text once, for as long as the settings say.

use crate::shelf::{Content, Entry, Shelf};
use crate::store;
use serde::{Deserialize, Serialize};

const LONGEST: usize = 512 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    #[default]
    Text,
    Link,
    Color,
    File,
}

impl Sort {
    pub fn of(text: &str) -> Sort {
        let text = text.trim();
        let single = !text.contains(char::is_whitespace);
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
        if is_color(text) {
            Sort::Color
        } else if single && ["http://", "https://", "www."].iter().any(|start| text.starts_with(start)) {
            Sort::Link
        } else if lines.peek().is_some() && lines.all(is_file) {
            Sort::File
        } else {
            Sort::Text
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Sort::Text => "Text",
            Sort::Link => "Link",
            Sort::Color => "Color",
            Sort::File => "File",
        }
    }
}

fn is_file(line: &str) -> bool {
    local_path(line, cfg!(windows)).is_some_and(|path| std::path::Path::new(path).exists())
}

/// The path in `line`, if it is certain to be on this computer. Just looking at anything
/// else, such as `//server/share`, makes Windows sign in to that server with the person's
/// name and password hash. Copied text can come from any web page, so it is never tried.
fn local_path(line: &str, windows: bool) -> Option<&str> {
    let path = line.strip_prefix("file://").unwrap_or(line);
    if windows {
        let path = path.strip_prefix('/').unwrap_or(path);
        let drive = matches!(path.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic());
        return drive.then_some(path);
    }
    // /net and /Network are where automounters reach out to other computers.
    let elsewhere = ["//", "/net/", "/Network/"].iter().any(|start| path.starts_with(start));
    (path.starts_with('/') && !elsewhere).then_some(path)
}

fn is_color(text: &str) -> bool {
    let lower = text.to_lowercase();
    parse_color(text).is_some() || (["rgb(", "rgba(", "hsl(", "hsla("].iter().any(|start| lower.starts_with(start)) && lower.ends_with(')'))
}

/// Read "#RGB", "#RRGGBB" and the same with an alpha at the end.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let digits: Vec<u8> = text.trim().strip_prefix('#')?.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    match digits.len() {
        3 | 4 => Some([0, 1, 2].map(|i| digits[i] * 17)),
        6 | 8 => Some([0, 2, 4].map(|i| digits[i] * 16 + digits[i + 1])),
        _ => None,
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Copied {
    pub text: String,
    pub sort: Sort,
}

impl Content for Copied {
    const FILE: &'static str = "clipboard.json";
}

impl Copied {
    /// The first line with something on it.
    pub fn title(&self) -> String {
        const LONGEST: usize = 120;
        match self.text.lines().map(str::trim).find(|l| !l.is_empty()) {
            None => "(only spaces)".into(),
            Some(line) if line.chars().count() > LONGEST => line.chars().take(LONGEST).chain(['…']).collect(),
            Some(line) => line.into(),
        }
    }
}

fn note(shelf: &mut Shelf<Copied>, text: &str) {
    let now = store::now_i64();
    match shelf.entries.iter_mut().find(|e| e.content.text == text) {
        Some(e) => {
            e.uses += 1;
            e.touched = now;
        }
        None => shelf.add(Copied { text: text.into(), sort: Sort::of(text) }).uses = 1,
    }
}

fn drop_old(shelf: &mut Shelf<Copied>, keep_days: u32) {
    let oldest = store::now_i64() - i64::from(keep_days) * 86_400;
    shelf.entries.retain(|e| e.pinned || e.touched >= oldest);
}

/// Take what is past its time off the disk, also when nothing new is copied.
pub fn forget_old(keep_days: u32) {
    let before = Shelf::<Copied>::load().entries.len();
    if history(keep_days).len() < before {
        Shelf::update(|s| drop_old(s, keep_days));
    }
}

/// Delete everything, pinned or not, and the rescue copies the store may have made.
pub fn forget_all() {
    Shelf::<Copied>::update(|s| s.entries.clear());
    store::remove_copies(Copied::FILE);
}

/// How often a clipboard owner that does not answer is asked again.
const TRIES: u8 = 3;

/// Decides which new clipboard texts are saved.
#[derive(Default)]
pub struct Watch {
    last: Option<String>,
    unanswered: u8,
}

impl Watch {
    /// Start with what is there already, which is not a new copy.
    pub fn starting_with(text: Option<String>) -> Watch {
        Watch { last: text, unanswered: 0 }
    }

    /// Take a text as seen without saving it.
    pub fn saw(&mut self, text: String) {
        *self = Watch::starting_with(Some(text));
    }

    /// Whether to save `text`. `secret` says if a password manager marked it, or None when
    /// nobody answered. Not knowing counts as secret: a lost entry can be copied again, a
    /// saved password cannot be taken back.
    pub fn is_worth_saving(&mut self, text: &str, secret: impl FnOnce() -> Option<bool>) -> bool {
        if self.last.as_deref() == Some(text) {
            return false;
        }
        let answer = secret();
        if answer.is_none() && self.unanswered + 1 < TRIES {
            self.unanswered += 1;
            return false;
        }
        self.saw(text.into());
        answer == Some(false)
    }
}

/// Remember one copy. Called by the background helper.
pub fn record(text: &str, keep_days: u32) {
    if text.trim().is_empty() || text.len() > LONGEST {
        return;
    }
    Shelf::update(|s| {
        note(s, text);
        drop_old(s, keep_days);
    });
}

/// The history without anything past its time: pinned first, then the newest.
pub fn history(keep_days: u32) -> Vec<Entry<Copied>> {
    let mut shelf = Shelf::load();
    drop_old(&mut shelf, keep_days);
    shelf.entries.sort_by_key(|e| (!e.pinned, crate::search::newest(e.touched)));
    shelf.entries
}

/// The text copied last.
pub fn latest() -> String {
    Shelf::<Copied>::load().entries.into_iter().max_by_key(|e| e.touched).map(|e| e.content.text).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_and_nonsense_is_not() {
        assert_eq!(parse_color("#ff8800"), Some([255, 136, 0]));
        assert_eq!(parse_color(" #f80c "), Some([255, 136, 0]));
        for bad in ["#abcdé", "#a€€a", "ff8800", "#", "#12345"] {
            assert_eq!(parse_color(bad), None);
        }
    }

    #[test]
    fn copies_are_sorted_into_kinds() {
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        assert_eq!(["hello", "https://a.b/c", "https://a.b and more", "rgb(1, 2, 3)", "#fff", root, "/no/such/file"].map(Sort::of), [Sort::Text, Sort::Link, Sort::Text, Sort::Color, Sort::Color, Sort::File, Sort::Text]);
    }

    #[test]
    fn copied_text_never_makes_windows_sign_in_somewhere() {
        for reaches_out in ["//evil.com/share/x", "file:////evil.com/share", "/\\evil.com\\share", "\\\\evil.com\\share", "file://evil.com/share", "/??/UNC/evil.com/share", "/c", "1:/x"] {
            assert_eq!(local_path(reaches_out, true), None, "{reaches_out}");
        }
        assert_eq!(["file:///C:/a.txt", "D:\\b"].map(|p| local_path(p, true)), [Some("C:/a.txt"), Some("D:\\b")]);
        for reaches_out in ["//evil.com/share", "file:////evil.com/x", "/net/evil.com/x", "/Network/Servers/x", "file://evil.com/x", "relative"] {
            assert_eq!(local_path(reaches_out, false), None, "{reaches_out}");
        }
        assert_eq!(["/etc", "file:///etc"].map(|p| local_path(p, false)), [Some("/etc"); 2]);
    }

    #[test]
    fn a_text_is_only_saved_when_it_is_known_not_to_be_secret() {
        let mut w = Watch::starting_with(Some("old".into()));
        assert!(!w.is_worth_saving("old", || Some(false)), "it was there before");
        assert!(w.is_worth_saving("new", || Some(false)) && !w.is_worth_saving("new", || Some(false)));
        assert!(!w.is_worth_saving("password", || Some(true)) && !w.is_worth_saving("password", || Some(false)));
        // An owner that answers late is asked again, one that never does is not trusted.
        assert!(!w.is_worth_saving("slow", || None) && w.is_worth_saving("slow", || Some(false)));
        assert!((0..TRIES).all(|_| !w.is_worth_saving("silent", || None)));
        assert!(!w.is_worth_saving("silent", || Some(false)));
    }

    #[test]
    fn a_repeated_copy_is_kept_once_and_old_ones_go() {
        let mut s = Shelf::default();
        for text in ["one", "two", "one"] {
            note(&mut s, text);
        }
        assert_eq!(s.entries.iter().map(|e| (e.content.text.as_str(), e.uses)).collect::<Vec<_>>(), [("one", 2), ("two", 1)]);
        s.entries.iter_mut().for_each(|e| e.touched -= 3 * 86_400);
        s.entries[1].pinned = true;
        drop_old(&mut s, 2);
        assert_eq!(s.entries.len(), 1);
        assert_eq!(s.entries[0].content.title(), "two");
    }
}
