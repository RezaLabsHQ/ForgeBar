//! A saved list of things that people add, pin, change and remove. The clipboard list,
//! snippets and bookmarks are each a shelf with their own kind of content.

use crate::store;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

/// What a shelf holds, and the file it is kept in.
pub trait Content: Serialize + DeserializeOwned + Default + Clone {
    const FILE: &'static str;
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default, bound = "T: Content")]
pub struct Entry<T> {
    pub id: u64,
    pub pinned: bool,
    pub uses: u32,
    pub added: i64,
    pub touched: i64,
    #[serde(flatten)]
    pub content: T,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default, bound = "T: Content")]
pub struct Shelf<T> {
    pub entries: Vec<Entry<T>>,
}

impl<T: Content> Shelf<T> {
    pub fn load() -> Self {
        store::load(T::FILE)
    }

    /// Change the saved shelf and return it.
    pub fn update(change: impl FnOnce(&mut Self)) -> Self {
        store::update(T::FILE, change)
    }

    pub fn get(&self, id: u64) -> Option<&Entry<T>> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Entry<T>> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    pub fn add(&mut self, content: T) -> &mut Entry<T> {
        let id = self.entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let now = store::now_i64();
        self.entries.push(Entry { id, pinned: false, uses: 0, added: now, touched: now, content });
        let last = self.entries.len() - 1;
        &mut self.entries[last]
    }

    /// Replace the content of `id`, or add a new entry when there is none.
    pub fn put(&mut self, id: Option<u64>, content: T) {
        match id.and_then(|id| self.get_mut(id)) {
            Some(e) => {
                e.content = content;
                e.touched = store::now_i64();
            }
            None => {
                self.add(content);
            }
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.entries.retain(|e| e.id != id);
    }

    pub fn toggle_pin(&mut self, id: u64) {
        if let Some(e) = self.get_mut(id) {
            e.pinned = !e.pinned;
        }
    }

    pub fn count_use(&mut self, id: u64) {
        if let Some(e) = self.get_mut(id) {
            e.uses += 1;
        }
    }
}

/// Read a JSON file with a list of objects, turning each into content. Skips the ones that do not fit.
pub fn read_list<T>(path: &std::path::Path, convert: impl Fn(&dyn Fn(&[&str]) -> String) -> Option<T>) -> Result<Vec<T>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("Could not read the file: {e}"))?;
    let list: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|e| format!("The file must hold a JSON list: {e}"))?;
    Ok(list
        .iter()
        .filter_map(|item| {
            // The first of these names that the object has.
            let text = |names: &[&str]| names.iter().find_map(|n| item.get(n)?.as_str()).unwrap_or("").trim().to_string();
            convert(&text)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
    #[serde(default)]
    struct Word {
        text: String,
    }
    impl Content for Word {
        const FILE: &'static str = "unused.json";
    }
    fn word(text: &str) -> Word {
        Word { text: text.into() }
    }

    #[test]
    fn entries_are_added_changed_and_removed() {
        let mut s = Shelf::<Word>::default();
        let a = s.add(word("a")).id;
        let b = s.add(word("b")).id;
        s.put(Some(a), word("A"));
        s.put(None, word("c"));
        s.toggle_pin(b);
        s.count_use(b);
        assert_eq!((s.get(a).unwrap().content.text.as_str(), s.get(b).unwrap().pinned, s.get(b).unwrap().uses), ("A", true, 1));
        s.remove(a);
        assert!(s.get(a).is_none() && s.entries.len() == 2);
        let copy: Shelf<Word> = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(copy.get(b).unwrap().content, word("b"));
    }
}
