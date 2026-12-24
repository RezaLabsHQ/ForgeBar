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
    let path = line.strip_prefix("file://").unwrap_or(line);
    path.starts_with('/') && std::path::Path::new(path).exists()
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
        assert_eq!(["hello", "https://a.b/c", "https://a.b and more", "rgb(1, 2, 3)", "#fff", "/", "/no/such/file"].map(Sort::of), [Sort::Text, Sort::Link, Sort::Text, Sort::Color, Sort::Color, Sort::File, Sort::Text]);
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
