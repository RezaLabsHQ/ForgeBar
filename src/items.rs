//! What the main search lists: ForgeBar's own tools, apps, system settings, bookmarks and files.

use crate::search::Searchable;
use crate::settings::Settings;
use crate::shelf::Shelf;
use crate::zones::{Place, PLACES};
use crate::{apps, bookmarks::Bookmark, daemon, files, platform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Clipboard,
    Emoji,
    Files,
    Ask,
    Snippets,
    NewSnippet,
    ImportSnippets,
    Bookmarks,
    NewBookmark,
    ImportBookmarks,
    Settings,
    Help,
    ResetPosition,
    Power(platform::Power),
    Quit,
}

pub struct ToolInfo {
    pub tool: Tool,
    /// Used in the settings file.
    pub id: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    pub icon: &'static str,
    pub color: &'static str,
    pub words: &'static [&'static str],
}

macro_rules! tools {
    ($($tool:expr, $id:literal, $name:literal, $detail:literal, $icon:literal $color:literal, $words:expr;)*) => {
        &[$(ToolInfo { tool: $tool, id: $id, name: $name, detail: $detail, icon: $icon, color: $color, words: &$words }),*]
    };
}

/// In the order they are listed.
pub const TOOLS: &[ToolInfo] = tools![
    Tool::Clipboard, "clipboard", "Clipboard", "Everything you copied", "clipboard-list" "orange", ["history", "paste", "copy"];
    Tool::Files, "files", "Find a file", "By name, in your folders", "file-search" "blue", ["search files", "documents", "folders"];
    Tool::Emoji, "emoji", "Emoji", "Find one by name", "smile" "yellow", ["symbols", "smiley"];
    Tool::Snippets, "snippets", "Snippets", "Text you use again and again", "text-quote" "red", ["templates"];
    Tool::Bookmarks, "bookmarks", "Bookmarks", "Links and folders you go back to", "bookmark" "magenta", ["links", "favorites"];
    Tool::Ask, "ask-ai", "Ask AI", "Chat with the service you set up", "message-square" "purple", ["chat", "question", "gpt"];
    Tool::NewSnippet, "new-snippet", "New snippet", "Save a text", "square-pen" "red", ["add", "create"];
    Tool::NewBookmark, "new-bookmark", "New bookmark", "Save a link", "link" "magenta", ["add", "create"];
    Tool::ImportSnippets, "import-snippets", "Import snippets", "From a JSON file", "download" "red", [];
    Tool::ImportBookmarks, "import-bookmarks", "Import bookmarks", "From a JSON file", "download" "magenta", [];
    Tool::Settings, "settings", "Settings", "Look, screen, privacy and more", "settings" "gray", ["preferences", "options"];
    Tool::Help, "help", "Help", "How ForgeBar works", "book-open" "gray", ["manual", "how to"];
    Tool::ResetPosition, "reset-position", "Move the window back", "Above the center, where it started", "crosshair" "gray", ["reset", "position", "center"];
    Tool::Power(platform::Power::Sleep), "sleep", "Sleep", "Pause this computer", "moon" "gray", ["suspend"];
    Tool::Power(platform::Power::Hibernate), "hibernate", "Hibernate", "Save everything and turn off", "snowflake" "gray", [];
    Tool::Power(platform::Power::Restart), "restart", "Restart", "Turn this computer off and on", "rotate-cw" "gray", ["reboot"];
    Tool::Power(platform::Power::Off), "shut-down", "Shut down", "Turn this computer off", "power" "gray", ["power off", "turn off"];
    Tool::Quit, "quit", "Quit ForgeBar", "Stops the helper too", "log-out" "gray", ["exit", "close"];
];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Tool(Tool),
    /// Its place in the app list.
    App(usize),
    /// Somewhere to put the window in front.
    Place(&'static Place),
    /// A page of the system's settings.
    Panel(&'static str),
    Bookmark(u64),
    File(String),
}

#[derive(Clone, Debug)]
pub enum Icon {
    /// A line icon by name, and its colour name when coloured icons are on.
    Tile(&'static str, &'static str),
    /// An icon file (png/svg) from the system theme.
    File(String),
    Emoji(&'static str),
    /// A small screen with this place marked.
    Place(&'static str),
    Folder,
    Document,
}

#[derive(Clone, Debug)]
pub struct Item {
    /// Names it in the usage counts.
    pub key: String,
    pub name: String,
    pub detail: String,
    /// What it is, in a word.
    pub label: &'static str,
    pub kind: Kind,
    pub icon: Icon,
    pub alias: String,
    pub words: Vec<String>,
}

impl Searchable for Item {
    fn fields(&self) -> Vec<(&str, f32)> {
        let mut fields = vec![(self.name.as_str(), 1.0), (self.detail.as_str(), 0.6)];
        fields.extend(self.words.iter().map(|w| (w.as_str(), 0.8)));
        if !self.alias.is_empty() {
            fields.push((&self.alias, 1.3));
        }
        fields
    }
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

fn tools(settings: &Settings) -> impl Iterator<Item = Item> + '_ {
    TOOLS.iter().filter(|t| !settings.hidden_tools.iter().any(|h| h == t.id)).map(|t| Item {
        key: format!("tool:{}", t.id),
        name: t.name.into(),
        detail: t.detail.into(),
        label: "",
        kind: Kind::Tool(t.tool),
        icon: Icon::Tile(t.icon, t.color),
        alias: settings.aliases.get(t.id).cloned().unwrap_or_default(),
        words: owned(t.words),
    })
}

fn app(place: usize, app: &apps::App) -> Item {
    let mut words = app.keywords.clone();
    if !app.generic_name.is_empty() {
        words.push(app.generic_name.clone());
    }
    Item {
        key: format!("app:{}", app.id),
        name: app.name.clone(),
        detail: String::new(),
        label: "App",
        kind: Kind::App(place),
        icon: if app.icon.is_empty() { Icon::Tile("app-window", "gray") } else { Icon::File(app.icon.clone()) },
        alias: String::new(),
        words,
    }
}

/// Where the window in front can go, on desktops that let us move it.
fn places() -> impl Iterator<Item = Item> {
    let works = platform::arranging().any();
    PLACES.iter().filter(move |_| works).map(|p| Item {
        key: p.item(),
        name: p.name.into(),
        detail: String::new(),
        label: "Window",
        kind: Kind::Place(p),
        icon: Icon::Place(p.id),
        alias: String::new(),
        words: owned(p.words).into_iter().chain(["window".into()]).collect(),
    })
}

fn panels() -> impl Iterator<Item = Item> {
    platform::settings_panels().into_iter().map(|(name, id, icon, words)| Item {
        key: format!("panel:{id}"),
        name: name.into(),
        detail: String::new(),
        label: "System setting",
        kind: Kind::Panel(id),
        icon: Icon::Tile(icon, "blue"),
        alias: String::new(),
        words: owned(words),
    })
}

/// Everything except files, grouped by kind and in the order an empty search shows it.
pub fn all(settings: &Settings, found: &[apps::App], bookmarks: &Shelf<Bookmark>) -> Vec<Item> {
    let bookmarks = bookmarks.entries.iter().map(|b| Item {
        key: format!("bookmark:{}", b.id),
        name: b.content.name.clone(),
        detail: b.content.link.clone(),
        label: "Bookmark",
        kind: Kind::Bookmark(b.id),
        icon: Icon::Tile("bookmark", "magenta"),
        alias: String::new(),
        words: Vec::new(),
    });
    tools(settings).chain(bookmarks).chain(found.iter().enumerate().map(|(i, a)| app(i, a))).chain(places()).chain(panels()).collect()
}

/// Everything there is, for a process that has nothing loaded yet. Takes tens of milliseconds.
pub fn everything(settings: &Settings) -> Vec<Item> {
    all(settings, &apps::load_apps(), &Shelf::load())
}

/// A name for an item that is not there now, such as an app that was removed.
pub fn fallback_name(key: &str) -> String {
    let (kind, rest) = key.split_once(':').unwrap_or(("", key));
    match kind {
        "file" => std::path::Path::new(rest).file_name().map_or_else(|| rest.into(), |n| n.to_string_lossy().into()),
        "tool" => TOOLS.iter().find(|t| t.id == rest).map_or_else(|| rest.into(), |t| t.name.into()),
        "bookmark" => "A bookmark that is gone".into(),
        "window" => Place::find(rest).map_or_else(|| rest.into(), |p| p.name.into()),
        _ => rest.trim_end_matches(".desktop").into(),
    }
}

/// Open an item that needs no window of ours. None when it does need one: most tools, and
/// bookmarks that ask for text first.
pub fn open_directly(item: &Item, found: &[apps::App], bookmarks: &Shelf<Bookmark>) -> Option<Result<(), String>> {
    match &item.kind {
        Kind::Tool(Tool::Settings) => Some(platform::spawn_detached(&platform::self_exe(), &["--settings".to_string()]).map_err(|e| e.to_string())),
        Kind::Tool(_) => None,
        Kind::App(place) => Some(found.get(*place).map_or(Err("This app is gone".into()), apps::launch)),
        // The helper does it once this process is out of the way.
        Kind::Place(place) => Some(daemon::arrange(place)),
        Kind::Panel(id) => Some(platform::open_settings_panel(id)),
        Kind::Bookmark(id) => match bookmarks.get(*id) {
            Some(b) if b.content.asks() => None,
            Some(b) => Some(b.open("")),
            None => Some(Err("This bookmark is gone".into())),
        },
        Kind::File(path) => Some(platform::open(path)),
    }
}

/// Do what a shortcut for `key` stands for. Ok(false) when the launcher has to open for it.
pub fn run_directly(key: &str) -> Result<bool, String> {
    let (found, bookmarks) = (apps::load_apps(), Shelf::load());
    let item = match key.strip_prefix("file:") {
        Some(path) => file(path),
        None => all(&Settings::default(), &found, &bookmarks).into_iter().find(|i| i.key == key),
    };
    let item = item.ok_or_else(|| format!("{} is gone, but still has a shortcut", fallback_name(key)))?;
    let Some(opened) = open_directly(&item, &found, &bookmarks) else { return Ok(false) };
    opened?;
    crate::usage::Usage::load().visit(key);
    Ok(true)
}

/// The item for a file someone opened before, if it is still there.
pub fn file(path: &str) -> Option<Item> {
    let p = std::path::Path::new(path);
    let is_dir = std::fs::metadata(p).ok()?.is_dir();
    Some(Item {
        key: format!("file:{path}"),
        name: p.file_name()?.to_string_lossy().into(),
        detail: p.parent().map(files::display_path).unwrap_or_default(),
        label: if is_dir { "Folder" } else { "File" },
        kind: Kind::File(path.into()),
        icon: if is_dir { Icon::Folder } else { Icon::Document },
        alias: String::new(),
        words: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_found_by_what_people_type() {
        let mut s = Settings::default();
        s.aliases.insert("emoji".into(), "zz".into());
        s.hidden_tools.push("quit".into());
        let items = all(&s, &[], &Shelf::default());
        for (typed, want) in [("clip", "Clipboard"), ("history", "Clipboard"), ("new sn", "New snippet"), ("reboot", "Restart"), ("prefer", "Settings"), ("zz", "Emoji"), ("shut", "Shut down"), ("manual", "Help")] {
            assert_eq!(crate::search::find(typed, &items, |_| 0.0).first().map(|i| i.name.as_str()), Some(want), "{typed}");
        }
        assert!(crate::search::find("quit", &items, |_| 0.0).iter().all(|i| i.kind != Kind::Tool(Tool::Quit)));
    }

    #[test]
    fn a_shortcut_without_its_item_still_has_a_name() {
        let names = ["app:org.gnome.Files.desktop", "file:/home/me/My notes.txt", "tool:clipboard", "odd"].map(fallback_name);
        assert_eq!(names, ["org.gnome.Files", "My notes.txt", "Clipboard", "odd"]);
    }

    #[test]
    fn every_tool_has_its_own_id_and_an_icon() {
        for (i, t) in TOOLS.iter().enumerate() {
            assert!(TOOLS[..i].iter().all(|o| o.id != t.id && o.tool != t.tool));
            assert!(crate::icons::exists(t.icon), "{}", t.icon);
        }
    }
}
