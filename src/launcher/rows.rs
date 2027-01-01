//! The rows each list shows.

use super::{List, View};
use crate::bookmarks::escape;
use crate::calc::{self, Sum};
use crate::clipboard::{Copied, Sort};
use crate::emoji::Emoji;
use crate::items::{self, Icon, Item, Kind};
use crate::search::{self, name_order};
use crate::shelf::Entry;
use crate::snippets::Snippet;
use crate::{files, platform, theme, ui};
use eframe::egui;
use std::ops::Range;

/// What a row stands for.
#[derive(Clone, Debug)]
pub enum What {
    Item(Item),
    Sum(Sum),
    /// The name of a search site, and the address that searches it.
    Web(&'static str, String),
    Ask(String),
    Copied(Entry<Copied>),
    Snippet(Entry<Snippet>),
    Emoji(Emoji),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub detail: String,
    pub label: String,
    pub icon: Icon,
    pub what: What,
}

/// One line on screen.
pub enum Line {
    Title(String),
    Rows(Range<usize>),
}

/// The list as it was built for `made_for`.
#[derive(Default)]
pub struct Rows {
    pub outdated: bool,
    made_for: Option<(usize, List, String)>,
    pub all: Vec<Row>,
    pub lines: Vec<Line>,
    pub columns: usize,
    pub empty: &'static str,
}

impl Rows {
    pub fn get(&self, i: usize) -> Option<&Row> {
        self.all.get(i)
    }

    /// The row reached from `from` with an arrow key. Moving down a grid keeps the column.
    pub fn step(&self, from: usize, along: isize, down: isize) -> usize {
        let last = self.all.len().saturating_sub(1);
        if along != 0 {
            return from.saturating_add_signed(along).min(last);
        }
        let ranges: Vec<&Range<usize>> = self.lines.iter().filter_map(|l| if let Line::Rows(r) = l { Some(r) } else { None }).collect();
        let Some(line) = ranges.iter().position(|r| r.contains(&from)) else { return 0 };
        match line.checked_add_signed(down).and_then(|l| ranges.get(l)) {
            Some(next) => (next.start + from - ranges[line].start).min(next.end - 1),
            None => from,
        }
    }

    fn lay_out(groups: Vec<Group>, columns: usize) -> (Vec<Row>, Vec<Line>) {
        let (mut all, mut lines) = (Vec::new(), Vec::new());
        for (title, rows) in groups {
            if rows.is_empty() {
                continue;
            }
            lines.push(Line::Title(title));
            let (start, end) = (all.len(), all.len() + rows.len());
            lines.extend((start..end).step_by(columns).map(|i| Line::Rows(i..(i + columns).min(end))));
            all.extend(rows);
        }
        (all, lines)
    }
}

type Group = (String, Vec<Row>);

fn group(title: &str, rows: impl IntoIterator<Item = Row>) -> Group {
    (title.to_string(), rows.into_iter().collect())
}

impl From<&Item> for Row {
    fn from(item: &Item) -> Row {
        Row { name: item.name.clone(), detail: item.detail.clone(), label: item.label.into(), icon: item.icon.clone(), what: What::Item(item.clone()) }
    }
}

impl From<&Emoji> for Row {
    fn from(e: &Emoji) -> Row {
        Row { name: e.name.into(), detail: String::new(), label: String::new(), icon: Icon::Emoji(e.symbol), what: What::Emoji(e.clone()) }
    }
}

impl From<&Entry<Copied>> for Row {
    fn from(e: &Entry<Copied>) -> Row {
        let icon = match e.content.sort {
            Sort::Text => Icon::Tile("type", "gray"),
            Sort::Link => Icon::Tile("link", "blue"),
            Sort::Color => Icon::Tile("pipette", "gray"),
            Sort::File => Icon::Document,
        };
        Row { name: e.content.title(), detail: String::new(), label: String::new(), icon, what: What::Copied(e.clone()) }
    }
}

impl From<&Entry<Snippet>> for Row {
    fn from(e: &Entry<Snippet>) -> Row {
        Row { name: e.content.name.clone(), detail: String::new(), label: e.content.keyword.clone(), icon: Icon::Tile("text-quote", "red"), what: What::Snippet(e.clone()) }
    }
}

const SEARCH_SITES: [(&str, &str); 4] =
    [("Google", "https://www.google.com/search?q="), ("DuckDuckGo", "https://duckduckgo.com/?q="), ("Bing", "https://www.bing.com/search?q="), ("Wikipedia", "https://en.wikipedia.org/w/index.php?search=")];

/// How many recent things an empty search starts with.
const RECENT: usize = 5;
/// How many files the main list shows; the file list shows more.
const FILES_AT_HOME: usize = 4;
/// The most that often using something adds to its score.
const USED_OFTEN: f32 = 0.3;
const EMOJI_COLUMNS: usize = 8;

impl super::Launcher {
    /// Build the list again if what it depends on changed.
    pub(super) fn build_rows(&mut self, ctx: &egui::Context) {
        let View::List { list, typed } = self.view() else {
            self.rows = Rows::default();
            return;
        };
        let wanted = (self.views.len(), *list, typed.clone());
        let same_search = self.rows.made_for.as_ref() == Some(&wanted);
        if same_search && !self.rows.outdated {
            return;
        }
        if wanted.1 == List::Emoji {
            self.emoji.retain(|e| ui::can_draw_emoji(ctx, e.symbol));
        }
        let typed = wanted.2.trim();
        let (groups, empty) = match wanted.1 {
            List::Home if typed.is_empty() => (self.home_rows(), ""),
            List::Home => (self.found_rows(typed), "Nothing found"),
            List::Clipboard => (self.copied_rows(typed), "Nothing here yet. What you copy shows up in this list."),
            List::Snippets => (self.snippet_rows(typed), "No snippets here"),
            List::Bookmarks => (self.bookmark_rows(typed), "No bookmarks here"),
            List::Emoji => (self.emoji_rows(typed), "No emoji with that name"),
            List::Files => self.file_rows(typed),
        };
        let columns = if wanted.1 == List::Emoji { EMOJI_COLUMNS } else { 1 };
        let (all, lines) = Rows::lay_out(groups, columns);
        if !same_search {
            self.chosen = 0;
            self.show_chosen = true;
        }
        self.chosen = self.chosen.min(all.len().saturating_sub(1));
        self.rows = Rows { outdated: false, made_for: Some(wanted), all, lines, columns, empty };
    }

    /// Nothing typed: what was used lately, then everything there is.
    fn home_rows(&self) -> Vec<Group> {
        let recent: Vec<Item> = self
            .usage
            .top("")
            .into_iter()
            .filter_map(|key| match key.strip_prefix("file:") {
                Some(path) => items::file(path),
                None => self.items.iter().find(|i| i.key == key).cloned(),
            })
            .take(RECENT)
            .collect();
        let seen = &recent;
        let rest = |wanted: fn(&Kind) -> bool| self.items.iter().filter(move |i| wanted(&i.kind) && !seen.iter().any(|r| r.key == i.key)).map(Row::from);
        vec![
            group("Lately", recent.iter().map(Row::from)),
            group("In ForgeBar", rest(|k| matches!(k, Kind::Tool(_)))),
            group("Bookmarks", rest(|k| matches!(k, Kind::Bookmark(_)))),
            group("Apps", rest(|k| matches!(k, Kind::App(_)))),
            group("Window", rest(|k| matches!(k, Kind::Place(_)))),
            group("System settings", rest(|k| matches!(k, Kind::Panel(_)))),
        ]
    }

    fn found_rows(&self, typed: &str) -> Vec<Group> {
        let sum = calc::evaluate(typed, &self.rates).map(|s| Row {
            name: s.answer.clone(),
            detail: s.expression.clone(),
            label: s.kind.into(),
            icon: Icon::Tile("calculator", "orange"),
            what: What::Sum(s),
        });
        let items = search::find(typed, &self.items, |i| USED_OFTEN * self.usage.share(&i.key));
        let found = if typed.chars().count() > 2 { files::search(&self.files, typed, FILES_AT_HOME) } else { Vec::new() };
        let web = SEARCH_SITES.iter().map(|(name, address)| Row {
            name: name.to_string(),
            detail: String::new(),
            label: "Website".into(),
            icon: Icon::Tile("globe", "blue"),
            what: What::Web(name, format!("{address}{}", escape(typed))),
        });
        let ask = Row { name: "Ask AI".into(), detail: String::new(), label: String::new(), icon: Icon::Tile("message-square", "purple"), what: What::Ask(typed.into()) };
        vec![
            group("Result", sum),
            group("Best matches", items.into_iter().map(Row::from)),
            group("Files", found.iter().filter_map(|path| items::file(path)).map(|i| Row::from(&i))),
            group(&format!("Look up \"{typed}\""), web.chain([ask])),
        ]
    }

    fn copied_rows(&self, typed: &str) -> Vec<Group> {
        let typed = typed.to_lowercase();
        let shown = self.copied.iter().filter(|e| self.only.is_none_or(|sort| sort == e.content.sort) && e.content.text.to_lowercase().contains(&typed));
        let (pinned, others): (Vec<_>, Vec<_>) = shown.partition(|e| e.pinned);
        let mut groups = vec![group("Pinned", pinned.into_iter().map(Row::from))];
        // The history comes sorted by time, so each day is one stretch of it.
        for e in others {
            let day = ui::day_name(e.touched);
            match groups.last_mut() {
                Some((title, rows)) if *title == day => rows.push(e.into()),
                _ => groups.push((day, vec![e.into()])),
            }
        }
        groups
    }

    fn snippet_rows(&self, typed: &str) -> Vec<Group> {
        if !typed.is_empty() {
            return vec![group("Best matches", search::find(typed, &self.snippets.entries, |_| 0.0).into_iter().map(Row::from))];
        }
        let mut sorted: Vec<_> = self.snippets.entries.iter().collect();
        sorted.sort_by_cached_key(|e| name_order(&e.content.name));
        let (pinned, others): (Vec<_>, Vec<_>) = sorted.into_iter().partition(|e| e.pinned);
        vec![group("Pinned", pinned.into_iter().map(Row::from)), group("All", others.into_iter().map(Row::from))]
    }

    fn bookmark_rows(&self, typed: &str) -> Vec<Group> {
        let items = self.items.iter().filter(|i| matches!(i.kind, Kind::Bookmark(_)));
        if !typed.is_empty() {
            return vec![group("Best matches", search::find(typed, items, |_| 0.0).into_iter().map(Row::from))];
        }
        let mut sorted: Vec<&Item> = items.collect();
        sorted.sort_by_cached_key(|i| name_order(&i.name));
        let is_pinned = |i: &&Item| matches!(i.kind, Kind::Bookmark(id) if self.bookmarks.get(id).is_some_and(|b| b.pinned));
        let (pinned, others): (Vec<_>, Vec<_>) = sorted.into_iter().partition(is_pinned);
        vec![group("Pinned", pinned.into_iter().map(Row::from)), group("All", others.into_iter().map(Row::from))]
    }

    fn emoji_rows(&self, typed: &str) -> Vec<Group> {
        let used = |e: &Emoji| self.usage.share(&format!("emoji:{}", e.symbol));
        if !typed.is_empty() {
            return vec![group("Best matches", search::find(typed, &self.emoji, |e| USED_OFTEN * used(e)).into_iter().map(Row::from))];
        }
        let by_symbol = |symbol: &str| self.emoji.iter().find(|e| e.symbol == symbol).map(Row::from);
        let often = self.usage.top("emoji:");
        let mut groups = vec![
            group("Pinned", self.settings.pinned_emoji.iter().filter_map(|s| by_symbol(s))),
            group("Used most", often.iter().filter_map(|key| by_symbol(&key["emoji:".len()..])).take(2 * EMOJI_COLUMNS)),
        ];
        for e in &self.emoji {
            match groups.last_mut() {
                Some((title, rows)) if title == e.group => rows.push(e.into()),
                _ => groups.push(group(e.group, [Row::from(e)])),
            }
        }
        groups
    }

    fn file_rows(&self, typed: &str) -> (Vec<Group>, &'static str) {
        if typed.is_empty() {
            let opened = self.usage.top("file:").into_iter().filter_map(|key| items::file(&key["file:".len()..])).take(20);
            return (vec![group("Opened here", opened.map(|i| Row::from(&i)))], "Type part of a file or folder name");
        }
        let found = files::search(&self.files, typed, files::MOST_RESULTS);
        let rows = found.iter().filter_map(|path| items::file(path)).map(|i| Row::from(&i));
        let empty = if !self.files_ready {
            "Reading your folders…"
        } else if found.is_empty() && self.settings.file_search_roots.is_empty() && !platform::reads_every_folder() {
            "No file with that name. Desktop, Documents and Downloads are left out until you allow Full Disk Access in Settings > General."
        } else {
            "No file with that name"
        };
        (vec![group("Best matches", rows)], empty)
    }

    pub(super) fn line_height(&self) -> f32 {
        if self.rows.columns > 1 {
            theme::EMOJI_H
        } else {
            self.pal.row_h
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(sizes: &[usize], columns: usize) -> Rows {
        let row = Row { name: String::new(), detail: String::new(), label: String::new(), icon: Icon::Folder, what: What::Ask(String::new()) };
        let groups = sizes.iter().map(|n| group("t", vec![row.clone(); *n])).collect();
        let (all, lines) = Rows::lay_out(groups, columns);
        Rows { all, lines, columns, ..Rows::default() }
    }

    #[test]
    fn arrows_walk_the_list_and_stop_at_its_ends() {
        let list = rows(&[2, 0, 1], 1);
        assert_eq!((list.all.len(), list.lines.len()), (3, 5));
        assert_eq!([(0, 1), (1, 1), (2, 1), (0, -1), (2, -1)].map(|(at, down)| list.step(at, 0, down)), [1, 2, 2, 0, 1]);
        assert_eq!(rows(&[], 1).step(0, 0, 1), 0);
    }

    #[test]
    fn arrows_keep_the_column_in_a_grid() {
        // Lines: 0-7, 8-9, then a new group with 10-14.
        let grid = rows(&[10, 5], 8);
        assert_eq!([(1, 1), (5, 1), (9, 1), (12, -1), (12, 1)].map(|(at, down)| grid.step(at, 0, down)), [9, 9, 11, 9, 12]);
        assert_eq!((grid.step(7, 1, 0), grid.step(0, -1, 0), grid.step(14, 1, 0)), (8, 0, 14));
    }
}
