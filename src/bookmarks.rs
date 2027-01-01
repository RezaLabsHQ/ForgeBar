//! Bookmarks: links, files and folders with a name. A link can hold `{query}`, which asks
//! for text when it opens, and `{clipboard}`.

use crate::search::Searchable;
use crate::shelf::{Content, Entry, Shelf};
use crate::snippets::fill;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Bookmark {
    pub name: String,
    pub link: String,
}

impl Content for Bookmark {
    const FILE: &'static str = "bookmarks.json";
}

impl Searchable for Entry<Bookmark> {
    fn fields(&self) -> Vec<(&str, f32)> {
        vec![(&self.content.name, 1.0), (&self.content.link, 0.7)]
    }
}

impl Bookmark {
    pub fn checked(name: &str, link: &str) -> Result<Bookmark, String> {
        if name.trim().is_empty() || link.trim().is_empty() {
            return Err("A bookmark needs a name and a link".into());
        }
        Ok(Bookmark { name: name.trim().into(), link: link.trim().into() })
    }

    pub fn asks(&self) -> bool {
        self.link.contains("{query}")
    }

    /// Where it leads once the blanks are filled. Text going into a web link is escaped.
    pub fn target(&self, typed: &str, clipboard: &str) -> String {
        let web = self.link.contains("://");
        fill(&self.link, |blank| {
            let text = match blank {
                "query" => typed,
                "clipboard" => clipboard,
                _ => return None,
            };
            Some(if web { escape(text) } else { text.to_string() })
        })
    }
}

impl Entry<Bookmark> {
    /// Open it with what was typed, and count that.
    pub fn open(&self, typed: &str) -> Result<(), String> {
        crate::platform::open(&self.content.target(typed, &crate::clipboard::latest()))?;
        Shelf::<Bookmark>::update(|s| s.count_use(self.id));
        Ok(())
    }
}

/// Percent-encode everything except the characters RFC 3986 calls unreserved.
pub fn escape(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn import(path: &std::path::Path) -> Result<usize, String> {
    let found = crate::shelf::read_list(path, |get| Bookmark::checked(&get(&["name", "title"]), &get(&["link", "url"])).ok())?;
    let n = found.len();
    Shelf::update(|s| found.into_iter().for_each(|x| s.put(None, x)));
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_cannot_change_the_link() {
        let b = Bookmark::checked("Docs", " https://docs.rs/?q={query}&c={clipboard} ").unwrap();
        assert!(b.asks());
        assert_eq!(b.target("a&b é", "{query}"), "https://docs.rs/?q=a%26b%20%C3%A9&c=%7Bquery%7D");
        assert_eq!(Bookmark::checked("Notes", "/home/me/{query}").unwrap().target("a b", ""), "/home/me/a b");
        assert!(Bookmark::checked("", "x").is_err() && Bookmark::checked("x", " ").is_err());
    }
}
