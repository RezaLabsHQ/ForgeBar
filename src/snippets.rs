//! Snippets: text people type often, with blanks that fill themselves in.

use crate::search::Searchable;
use crate::shelf::{Content, Entry, Shelf};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Snippet {
    pub name: String,
    pub keyword: String,
    pub text: String,
}

impl Content for Snippet {
    const FILE: &'static str = "snippets.json";
}

impl Searchable for Entry<Snippet> {
    fn fields(&self) -> Vec<(&str, f32)> {
        vec![(&self.content.name, 1.0), (&self.content.keyword, 1.1), (&self.content.text, 0.7)]
    }
}

impl Snippet {
    pub fn checked(name: &str, keyword: &str, text: &str) -> Result<Snippet, String> {
        if name.trim().is_empty() || text.is_empty() {
            return Err("A snippet needs a name and some text".into());
        }
        Ok(Snippet { name: name.trim().into(), keyword: keyword.trim().into(), text: text.into() })
    }

    /// The text with its blanks filled in.
    pub fn filled(&self, clipboard: &str) -> String {
        let now = jiff::ZonedDateTime::now();
        let time = |format: &str| now.strftime(format).to_string();
        fill(&self.text, |blank| match blank {
            "clipboard" => Some(clipboard.to_string()),
            "date" => Some(time("%-d %b %Y")),
            "time" => Some(time("%H:%M")),
            "datetime" => Some(time("%-d %b %Y at %H:%M")),
            "day" => Some(time("%A")),
            _ => None,
        })
    }
}

/// Replace each `{name}` that `value` knows. What goes in is never searched for more blanks.
pub fn fill(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        match rest.find('}').and_then(|close| Some((close, value(&rest[1..close])?))) {
            Some((close, v)) => {
                out.push_str(&v);
                rest = &rest[close + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

pub fn import(path: &std::path::Path) -> Result<usize, String> {
    let found = crate::shelf::read_list(path, |get| Snippet::checked(&get(&["name", "title"]), &get(&["keyword"]), &get(&["text", "snippet"])).ok())?;
    let n = found.len();
    Shelf::update(|s| found.into_iter().for_each(|x| s.put(None, x)));
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blanks_are_filled_once() {
        let s = |text: &str| Snippet { text: text.into(), ..Default::default() }.filled("{date}");
        assert_eq!(s("Hi {clipboard}!"), "Hi {date}!");
        assert_eq!(s("{unknown} {} { {{clipboard}} é"), "{unknown} {} { {{date}} é");
        assert!(!s("{day}, {time}").contains('{'));
    }
}
