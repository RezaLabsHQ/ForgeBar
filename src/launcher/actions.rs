//! What can be done in a view or with the chosen row. The first action is the main one.

use super::rows::What;
use super::{List, View};
use crate::clipboard::Sort;
use crate::items::{Item, Kind, Tool};
use crate::{emoji, files, platform};
use eframe::egui::{self, Event, Key};
use std::path::PathBuf;

/// The main modifier key.
const MAIN: &str = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
const SHIFT: &str = if cfg!(target_os = "macos") { "⇧" } else { "Shift" };

/// A key and what is held with it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Keys {
    main: bool,
    shift: bool,
    key: Key,
}

impl Keys {
    pub const fn plain(key: Key) -> Keys {
        Keys { main: false, shift: false, key }
    }
    pub const fn with_main(key: Key) -> Keys {
        Keys { main: true, shift: false, key }
    }
    const fn with_shift(self) -> Keys {
        Keys { shift: true, ..self }
    }

    pub fn modifiers(self) -> u8 {
        self.main as u8 + self.shift as u8
    }

    pub fn labels(self) -> Vec<String> {
        let mut held = [(self.main, MAIN), (self.shift, SHIFT)];
        if cfg!(target_os = "macos") {
            // Macs write ⇧⌘C.
            held.reverse();
        }
        let mut labels: Vec<String> = held.into_iter().filter(|(held, _)| *held).map(|(_, name)| name.to_string()).collect();
        labels.push(match self.key {
            Key::Enter => ui_enter(),
            Key::Delete => "Del".into(),
            key => key.symbol_or_name().into(),
        });
        labels
    }

    /// On a Mac, Cmd+Backspace deletes as well. Only while the search field is empty: with
    /// text in it, those keys empty the field, and holding them on must not go on to delete.
    pub fn take_as_delete(self, ctx: &egui::Context) -> bool {
        let held_on = ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { key: Key::Backspace, repeat: true, .. })));
        cfg!(target_os = "macos") && !held_on && self.main && self.key == DELETE.key && Keys { key: Key::Backspace, ..self }.take(ctx)
    }

    /// Take one press of exactly these keys out of this frame.
    pub fn take(self, ctx: &egui::Context) -> bool {
        ctx.input_mut(|input| {
            let held = input.modifiers;
            let press = input.events.iter().position(|e| {
                // Any press of C with the main key arrives as "copy", also with Shift held.
                let copy = matches!(e, Event::Copy) && self.key == Key::C && self.main && held.command && held.shift == self.shift && !held.alt;
                copy || matches!(e, Event::Key { key, pressed: true, modifiers: m, .. }
                    if *key == self.key && !m.alt && m.shift == self.shift && m.command == self.main && (self.main || !m.ctrl))
            });
            press.map(|i| input.events.remove(i)).is_some()
        })
    }
}

/// `ui::keycap` draws this one itself.
fn ui_enter() -> String {
    "↵".into()
}

const ENTER: Keys = Keys::plain(Key::Enter);
const OTHER_WAY: Keys = Keys::plain(Key::Enter).with_shift();
const COPY: Keys = Keys::with_main(Key::C).with_shift();
const CHANGE: Keys = Keys::with_main(Key::E);
const NEW: Keys = Keys::with_main(Key::N);
const PIN: Keys = Keys::with_main(Key::P);
const SAVE: Keys = Keys::with_main(Key::S);
const SHORTCUT: Keys = Keys::with_main(Key::K).with_shift();
const UPDATE: Keys = Keys::with_main(Key::R);
const FILTER: Keys = Keys::with_main(Key::F);
// Mac keyboards often have no Delete key, and Cmd+Backspace empties the search field.
const DELETE: Keys = Keys::with_main(if cfg!(target_os = "macos") { Key::D } else { Key::Delete });

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Copied,
    Snippets,
    Bookmarks,
}

#[derive(Clone, Debug)]
pub enum Do {
    Open(Item),
    Tool(Tool),
    Visit(String),
    Reveal(PathBuf),
    Copy(String),
    Paste(String),
    PasteEmoji(&'static str),
    PinEmoji(&'static str),
    /// Fill in a snippet, then paste it (true) or copy it.
    UseSnippet(u64, bool),
    Forget(String),
    Search(String),
    UpdateRates,
    Only(Option<Sort>),
    New(Which),
    Change(Which, u64),
    Pin(Which, u64),
    Delete(Which, u64),
    Clear(Which),
    Trash(PathBuf),
    Save,
    Fill,
    Ask(String),
    NewChat,
    /// Choose keys that open this item from anywhere.
    Shortcut(String),
}

/// Asked before something that cannot be undone.
#[derive(Clone, Debug)]
pub struct Question {
    pub title: String,
    pub text: &'static str,
}

#[derive(Clone, Debug)]
pub struct Action {
    pub name: String,
    pub keys: Option<Keys>,
    pub run: Do,
    pub question: Option<Question>,
}

fn action(name: impl Into<String>, keys: impl Into<Option<Keys>>, run: Do) -> Action {
    Action { name: name.into(), keys: keys.into(), run, question: None }
}

impl Action {
    fn asking(self, title: impl Into<String>, text: &'static str) -> Action {
        Action { question: Some(Question { title: title.into(), text }), ..self }
    }
}

/// The actions whose name holds what was typed.
pub fn matching<'a>(actions: &'a [Action], typed: &str) -> Vec<&'a Action> {
    let typed = typed.trim().to_lowercase();
    actions.iter().filter(|a| a.name.to_lowercase().contains(&typed)).collect()
}

/// The kinds the clipboard list can be narrowed to, in the order they are shown.
pub const FILTERS: [(Option<Sort>, &str); 5] = [(None, "All"), (Some(Sort::Text), "Text"), (Some(Sort::Link), "Links"), (Some(Sort::Color), "Colors"), (Some(Sort::File), "Files")];

const GONE: &str = "It can't be brought back.";
const UNSAVED: &str = "Apps may lose work you have not saved.";

impl super::Launcher {
    pub(super) fn actions(&self) -> Vec<Action> {
        let mut list = match self.view() {
            View::List { .. } => self.row_actions(),
            View::Form(form) => vec![action(form.title(), Keys::with_main(Key::Enter), Do::Save), action("Save", SAVE, Do::Save)],
            View::Fill { .. } => vec![action("Open", ENTER, Do::Fill)],
            View::Ask { typed } => {
                let mut v = Vec::new();
                if !typed.trim().is_empty() && self.answer_slot.is_none() {
                    v.push(action("Ask", ENTER, Do::Ask(typed.clone())));
                }
                if let Some(answer) = self.chat.messages.iter().rev().find(|m| m.role == "assistant") {
                    v.push(action("Copy the last answer", COPY, Do::Copy(answer.content.clone())));
                }
                v.push(action("Start over", NEW, Do::NewChat));
                v
            }
            View::Help => vec![action("Open settings", ENTER, Do::Tool(Tool::Settings))],
        };
        // Things that go with the list, whatever is chosen in it.
        match self.list() {
            Some(List::Clipboard) => {
                let next = FILTERS.iter().position(|(sort, _)| *sort == self.only).map_or(0, |i| (i + 1) % FILTERS.len());
                list.push(action("Show another kind", FILTER, Do::Only(FILTERS[next].0)));
                if !self.copied.is_empty() {
                    list.push(action("Clear the clipboard list", DELETE.with_shift(), Do::Clear(Which::Copied)).asking("Clear the clipboard list?", "Everything that is not pinned goes. It can't be brought back."));
                }
            }
            Some(List::Snippets) => {
                list.push(action("New snippet", NEW, Do::New(Which::Snippets)));
                if !self.snippets.entries.is_empty() {
                    list.push(action("Delete all snippets", DELETE.with_shift(), Do::Clear(Which::Snippets)).asking("Delete all snippets?", "They can't be brought back."));
                }
            }
            Some(List::Bookmarks) => {
                list.push(action("New bookmark", NEW, Do::New(Which::Bookmarks)));
                if !self.bookmarks.entries.is_empty() {
                    list.push(action("Delete all bookmarks", DELETE.with_shift(), Do::Clear(Which::Bookmarks)).asking("Delete all bookmarks?", "They can't be brought back."));
                }
            }
            _ => {}
        }
        list
    }

    fn row_actions(&self) -> Vec<Action> {
        let Some(row) = self.rows.get(self.chosen) else { return Vec::new() };
        match &row.what {
            What::Item(item) => self.item_actions(item),
            What::Sum(sum) => vec![
                action("Copy the result", ENTER, Do::Copy(sum.answer.clone())),
                action("Continue with the result", OTHER_WAY, Do::Search(sum.answer.clone())),
                action("Copy the whole line", COPY, Do::Copy(format!("{} = {}", sum.expression, sum.answer))),
                action("Update exchange rates", UPDATE, Do::UpdateRates),
            ],
            What::Web(site, address) => vec![action(format!("Search {site}"), ENTER, Do::Visit(address.clone()))],
            What::Ask(question) => vec![action("Ask AI", ENTER, Do::Ask(question.clone()))],
            What::Copied(e) => {
                let text = &e.content.text;
                let mut v = vec![action("Paste", ENTER, Do::Paste(text.clone())), action("Copy", OTHER_WAY, Do::Copy(text.clone()))];
                if e.content.sort == Sort::Link {
                    let link = text.trim();
                    let link = if link.contains("://") { link.to_string() } else { format!("https://{link}") };
                    v.push(action("Open the link", Keys::with_main(Key::O), Do::Visit(link)));
                }
                v.extend(kept(Which::Copied, e.id, e.pinned, None));
                v
            }
            What::Snippet(e) => {
                let mut v = vec![
                    action("Paste", ENTER, Do::UseSnippet(e.id, true)),
                    action("Copy", OTHER_WAY, Do::UseSnippet(e.id, false)),
                    action("Change", CHANGE, Do::Change(Which::Snippets, e.id)),
                ];
                v.extend(kept(Which::Snippets, e.id, e.pinned, Some(&e.content.name)));
                v
            }
            What::Emoji(e) => {
                let pinned = self.settings.pinned_emoji.iter().any(|p| p == e.symbol);
                vec![
                    action("Paste", ENTER, Do::PasteEmoji(e.symbol)),
                    action("Copy", OTHER_WAY, Do::Copy(e.symbol.into())),
                    action("Copy its code", COPY, Do::Copy(emoji::code_points(e.symbol))),
                    action(if pinned { "Unpin" } else { "Pin to the top" }, PIN, Do::PinEmoji(e.symbol)),
                ]
            }
        }
    }

    pub(super) fn item_actions(&self, item: &Item) -> Vec<Action> {
        let mut open = action("Open", ENTER, Do::Open(item.clone()));
        let mut more = Vec::new();
        match &item.kind {
            Kind::Tool(Tool::Power(power)) => {
                open.name = item.name.clone();
                match power {
                    platform::Power::Restart => open = open.asking("Restart now?", UNSAVED),
                    platform::Power::Off => open = open.asking("Shut down now?", UNSAVED),
                    _ => {}
                }
            }
            Kind::Place(_) => open.name = "Move the window".into(),
            Kind::Tool(_) | Kind::Panel(_) => {}
            Kind::App(place) => {
                if let Some(app) = self.apps.get(*place) {
                    more.push(action("Show its file", OTHER_WAY, Do::Reveal(app.path.clone())));
                    more.push(action("Copy its name", COPY, Do::Copy(app.name.clone())));
                }
            }
            Kind::Bookmark(id) => {
                if let Some(e) = self.bookmarks.get(*id) {
                    more.push(action("Copy the link", COPY, Do::Copy(e.content.link.clone())));
                    more.push(action("Change", CHANGE, Do::Change(Which::Bookmarks, *id)));
                    more.extend(kept(Which::Bookmarks, *id, e.pinned, Some(&e.content.name)));
                }
            }
            Kind::File(path) => {
                let file = PathBuf::from(path);
                more.push(action("Show in its folder", OTHER_WAY, Do::Reveal(file.clone())));
                more.push(action("Copy the path", COPY, Do::Copy(path.clone())));
                more.push(action("Move to the trash", DELETE, Do::Trash(file.clone())).asking(format!("Move \"{}\" to the trash?", item.name), "You can take it out again in your file manager."));
                if let Some(folder) = file.parent() {
                    more.push(action(format!("Open {}", files::display_path(folder)), None, Do::Visit(folder.to_string_lossy().into())));
                }
            }
        }
        let has_keys = self.settings.shortcuts.get(&item.key).is_some();
        more.push(action(if has_keys { "Change its shortcut" } else { "Set a shortcut" }, SHORTCUT, Do::Shortcut(item.key.clone())));
        if self.usage.knows(&item.key) {
            more.push(action("Forget how often I use this", None, Do::Forget(item.key.clone())));
        }
        more.insert(0, open);
        more
    }
}

/// What every entry on a shelf can do. Named ones are worth asking about before they go.
fn kept(which: Which, id: u64, pinned: bool, name: Option<&str>) -> [Action; 2] {
    let delete = action("Delete", DELETE, Do::Delete(which, id));
    [
        action(if pinned { "Unpin" } else { "Pin to the top" }, PIN, Do::Pin(which, id)),
        match name {
            Some(name) => delete.asking(format!("Delete \"{name}\"?"), GONE),
            None => delete,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_taken_only_on_an_exact_press() {
        let press = |key, modifiers| {
            let ctx = egui::Context::default();
            let event = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            ctx.input_mut(|i| i.events.push(event));
            ctx
        };
        let main = egui::Modifiers::COMMAND;
        assert!(COPY.take(&press(Key::C, main | egui::Modifiers::SHIFT)));
        assert!(!COPY.take(&press(Key::C, main)));
        assert!(!ENTER.take(&press(Key::Enter, egui::Modifiers::ALT)) && !ENTER.take(&press(Key::Enter, egui::Modifiers::SHIFT)));
        // This is how the real thing arrives, and plain copying stays with the text field.
        for (modifiers, taken) in [(main | egui::Modifiers::SHIFT, true), (main, false)] {
            let ctx = egui::Context::default();
            ctx.input_mut(|i| {
                i.modifiers = modifiers;
                i.events.push(Event::Copy);
            });
            assert_eq!(COPY.take(&ctx), taken);
        }
        assert_eq!(DELETE.take_as_delete(&press(Key::Backspace, main)), cfg!(target_os = "macos"));
        let held_on = egui::Context::default();
        held_on.input_mut(|i| i.events.push(Event::Key { key: Key::Backspace, physical_key: None, pressed: true, repeat: true, modifiers: main }));
        assert!(!DELETE.take_as_delete(&held_on));
        assert!(!PIN.take_as_delete(&press(Key::Backspace, main)));
        let ctx = press(Key::Enter, egui::Modifiers::NONE);
        assert!(ENTER.take(&ctx) && !ENTER.take(&ctx));
        assert_eq!(COPY.labels(), if cfg!(target_os = "macos") { ["⇧", "⌘", "C"] } else { ["Ctrl", "Shift", "C"] });
    }
}
