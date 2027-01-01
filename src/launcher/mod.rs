//! The launcher window. This file holds its state and what happens in it; `rows` builds the
//! lists, `actions` says what can be done with a row, and `draw` puts it all on screen.

mod actions;
mod draw;
mod rows;

use crate::bookmarks::Bookmark;
use crate::clipboard::{self, Copied, Sort};
use crate::items::{self, Item, Kind, Tool};
use crate::platform::glass::Glass;
use crate::settings::{Settings, Spot};
use crate::shelf::{Entry, Shelf};
use crate::snippets::Snippet;
use crate::theme::{self, Palette};
use crate::{ai, apps, bookmarks, calc, daemon, emoji, files, platform, screens, snippets, store, ui, usage::Usage};
use actions::{Action, Do, Which};
use eframe::egui::{self, Event, Key, Vec2};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// The window system may answer late or change the scale on another screen, so the
/// position is checked for a few frames.
const PLACE_FRAMES: u32 = 24;
const PLACE_MOVES: u32 = 4;
const NOTICE_TIME: Duration = Duration::from_millis(2600);

fn start_height(s: &Settings) -> f32 {
    if s.compact_mode {
        theme::SEARCH_H
    } else {
        theme::WINDOW_H
    }
}

/// What the launcher opens with.
pub enum Start {
    Home,
    /// Something with a shortcut, by its key.
    Item(String),
    /// A shortcut that did not work, and why.
    Problem(String),
    /// Draw into this file and exit.
    Picture(PathBuf),
}

/// What another ForgeBar process asks of this window.
enum Asked {
    Close,
    Open(String),
}

/// Open the launcher.
pub fn run(start: Start) -> Result<(), String> {
    let (start, picture) = match start {
        Start::Picture(path) => (Start::Home, Some(path)),
        other => (other, None),
    };
    let settings = Settings::load();
    let shot = picture.is_some();
    let mut window = egui::ViewportBuilder::default()
        .with_title(crate::APP_NAME)
        .with_app_id(crate::APP_ID)
        .with_inner_size([theme::WINDOW_W, start_height(&settings)])
        .with_resizable(false)
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_transparent(!shot)
        .with_icon(Arc::new(crate::logo::icon_data(64)));
    if shot {
        // Never take focus from the person while a check runs.
        window = window.with_active(false);
    }
    let mut native = ui::native_options(window, false);
    // Screens are read as late as possible: Windows reports true pixels only once the
    // window system has started.
    let screen = std::rc::Rc::new(std::cell::RefCell::new(None));
    let (found, for_screen) = (screen.clone(), settings.clone());
    native.window_builder = Some(Box::new(move |window| {
        let Some(s) = screens::for_launcher(&for_screen) else { return window };
        let at = screens::place(s.rect, s.unit, for_screen.spot, for_screen.dragged_to);
        let window = window.with_position((at.to_vec2() / s.unit).to_pos2());
        *found.borrow_mut() = Some(s);
        window
    }));
    eframe::run_native(crate::APP_NAME, native, Box::new(move |cc| Ok(Box::new(Launcher::new(cc, settings, start, picture, screen.take())) as Box<dyn eframe::App>))).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- views

/// The views that are a list under a search field.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum List {
    Home,
    Clipboard,
    Snippets,
    Bookmarks,
    Emoji,
    Files,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FormKind {
    Snippet,
    Bookmark,
    ImportSnippets,
    ImportBookmarks,
}

struct Field {
    label: &'static str,
    hint: &'static str,
    note: &'static str,
    tall: bool,
    value: String,
}

struct Form {
    kind: FormKind,
    /// The entry being changed; none for a new one.
    id: Option<u64>,
    fields: Vec<Field>,
    error: String,
}

impl Form {
    fn new(kind: FormKind, id: Option<u64>, values: &[&str]) -> Form {
        let layout: &[(&str, &str, &str, bool)] = match kind {
            FormKind::Snippet => &[
                ("Name", "Email signature", "", false),
                ("Text", "Kind regards, …", "{date}, {time}, {datetime}, {day} and {clipboard} fill themselves in", true),
                ("Keyword", "sig", "Another word to find it by, if you like", false),
            ],
            FormKind::Bookmark => &[("Name", "Rust docs", "", false), ("Link", "https://docs.rs/releases/search?query={query}", "A web link, file or folder. {query} asks for text first, {clipboard} takes what you copied last", false)],
            FormKind::ImportSnippets => &[("JSON file", "~/Downloads/snippets.json", "A list of objects with name, text and keyword. You can also drop the file here", false)],
            FormKind::ImportBookmarks => &[("JSON file", "~/Downloads/bookmarks.json", "A list of objects with name and link. You can also drop the file here", false)],
        };
        let fields = layout.iter().enumerate().map(|(i, &(label, hint, note, tall))| Field { label, hint, note, tall, value: values.get(i).unwrap_or(&"").to_string() }).collect();
        Form { kind, id, fields, error: String::new() }
    }

    fn title(&self) -> &'static str {
        match (self.kind, self.id) {
            (FormKind::Snippet, None) => "New snippet",
            (FormKind::Snippet, _) => "Change snippet",
            (FormKind::Bookmark, None) => "New bookmark",
            (FormKind::Bookmark, _) => "Change bookmark",
            (FormKind::ImportSnippets, _) => "Import snippets",
            (FormKind::ImportBookmarks, _) => "Import bookmarks",
        }
    }

    /// Save what was filled in. Returns what to tell the person.
    fn save(&self) -> Result<String, String> {
        let value = |i: usize| self.fields[i].value.as_str();
        let file = || {
            let path = value(0).trim().trim_matches(['"', '\'']).trim_start_matches("file://");
            path.strip_prefix("~/").map_or_else(|| PathBuf::from(path), |rest| store::home_dir().join(rest))
        };
        let imported = |n: usize| if n == 1 { "1 added".to_string() } else { format!("{n} added") };
        match self.kind {
            FormKind::Snippet => {
                let snippet = Snippet::checked(value(0), value(2), value(1))?;
                Shelf::update(|s| s.put(self.id, snippet));
                Ok("Snippet saved".into())
            }
            FormKind::Bookmark => {
                let bookmark = Bookmark::checked(value(0), value(1))?;
                Shelf::update(|s| s.put(self.id, bookmark));
                Ok("Bookmark saved".into())
            }
            FormKind::ImportSnippets => snippets::import(&file()).map(imported),
            FormKind::ImportBookmarks => bookmarks::import(&file()).map(imported),
        }
    }
}

enum View {
    List { list: List, typed: String },
    Form(Form),
    /// Asks for the text a bookmark needs.
    Fill { bookmark: Entry<Bookmark>, typed: String },
    Ask { typed: String },
    Help,
}

impl View {
    fn list(list: List) -> View {
        View::List { list, typed: String::new() }
    }

    fn title(&self) -> &str {
        match self {
            View::List { list, .. } => match list {
                List::Home => crate::APP_NAME,
                List::Clipboard => "Clipboard",
                List::Snippets => "Snippets",
                List::Bookmarks => "Bookmarks",
                List::Emoji => "Emoji",
                List::Files => "Files",
            },
            View::Form(form) => form.title(),
            View::Fill { bookmark, .. } => &bookmark.content.name,
            View::Ask { .. } => "Ask AI",
            View::Help => "Help",
        }
    }

    fn hint(&self) -> &'static str {
        match self {
            View::List { list, .. } => match list {
                List::Home => "Open, find or calculate…",
                List::Clipboard => "Find something you copied…",
                List::Snippets => "Find a snippet…",
                List::Bookmarks => "Find a bookmark…",
                List::Emoji => "Find an emoji…",
                List::Files => "Find a file or folder…",
            },
            View::Fill { .. } => "What should it open with?",
            View::Ask { .. } => "Ask anything…",
            _ => "",
        }
    }

    fn typed(&self) -> &str {
        match self {
            View::List { typed, .. } | View::Fill { typed, .. } | View::Ask { typed } => typed,
            _ => "",
        }
    }

    fn typed_mut(&mut self) -> Option<&mut String> {
        match self {
            View::List { typed, .. } | View::Fill { typed, .. } | View::Ask { typed } => Some(typed),
            _ => None,
        }
    }
}

/// The list of actions that opens above the bar.
#[derive(Default)]
struct Menu {
    open: bool,
    typed: String,
    at: usize,
}

struct Notice {
    text: String,
    good: bool,
    since: Instant,
}

/// Where a background thread leaves its result.
type Slot<T> = Arc<Mutex<Option<T>>>;

fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Slot<T> {
    let slot = Arc::new(Mutex::new(None));
    let theirs = slot.clone();
    std::thread::spawn(move || {
        let result = work();
        if let Ok(mut s) = theirs.lock() {
            *s = Some(result);
        }
    });
    slot
}

fn take<T>(slot: &mut Option<Slot<T>>) -> Option<T> {
    let result = slot.as_ref()?.lock().ok()?.take()?;
    *slot = None;
    Some(result)
}

/// Drawing the launcher into a file, for checks and pictures.
struct Picture {
    path: PathBuf,
    asked: bool,
}

pub struct Launcher {
    pal: Palette,
    glass: Glass,
    settings: Settings,
    /// Never empty: the first one is the main list.
    views: Vec<View>,
    rows: rows::Rows,
    chosen: usize,
    show_chosen: bool,
    focus_first: bool,
    menu: Menu,
    question: Option<Action>,
    notice: Option<Notice>,

    items: Vec<Item>,
    apps: Vec<apps::App>,
    usage: Usage,
    copied: Vec<Entry<Copied>>,
    only: Option<Sort>,
    snippets: Shelf<Snippet>,
    bookmarks: Shelf<Bookmark>,
    emoji: Vec<emoji::Emoji>,
    files: Vec<String>,
    files_ready: bool,
    rates: calc::Rates,
    /// Rates are fetched at most once per window, and only for someone who converts money.
    asked_for_rates: bool,
    chat: ai::Chat,
    icons: apps::IconFinder,

    files_slot: Option<Slot<Vec<String>>>,
    rates_slot: Option<Slot<Result<calc::Rates, String>>>,
    answer_slot: Option<Slot<Result<String, String>>>,
    asked: mpsc::Receiver<Asked>,
    /// The item whose shortcut led to the view on screen.
    opened_for: Option<String>,

    picture: Option<Picture>,
    frames: u32,
    started: Instant,
    had_focus: bool,
    /// When another window took the focus.
    left: Option<Instant>,
    /// The system asked something, so the focus has to be taken back afterwards.
    interrupted: bool,
    closing: bool,
    height: f32,
    dragged: bool,
    /// The screen this window belongs on, and how many frames and moves are left to get it there.
    screen: Option<screens::Screen>,
    place_frames: u32,
    place_moves: u32,
}

impl Launcher {
    fn new(cc: &eframe::CreationContext<'_>, settings: Settings, start: Start, picture: Option<PathBuf>, screen: Option<screens::Screen>) -> Launcher {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        ui::setup_fonts(&cc.egui_ctx);
        let shot = picture.is_some();
        #[cfg(target_os = "macos")]
        if !shot {
            platform::show_on_every_space();
        }
        let radius = Palette::for_settings(&settings, false).radius;
        let glass = Glass::new(cc, settings.look.glass && !shot, settings.is_dark(), Some(radius));
        let mut pal = Palette::for_settings(&settings, glass.active);
        if shot {
            pal.alpha = 1.0;
        } else if cfg!(windows) && glass.active {
            // Acrylic fills the whole rectangle; the system rounds the corners itself.
            pal.radius = 0.0;
        }
        ui::setup_style(&cc.egui_ctx, &pal);

        let (ask, asked) = mpsc::channel();
        if !shot {
            let ctx = cc.egui_ctx.clone();
            let _ = crate::ipc::listen(&crate::ipc::window_socket(), move |cmd, payload| {
                let _ = match cmd {
                    "toggle" | "close" => ask.send(Asked::Close),
                    "open" => ask.send(Asked::Open(payload.into())),
                    _ => return "unknown".into(),
                };
                ctx.request_repaint();
                "ok".into()
            });
        }

        // The helper keeps a list of files; without it, make one now.
        let (roots, hidden) = (settings.search_roots(), settings.file_search_hidden);
        let files_slot = in_background(move || {
            files::load_cache().unwrap_or_else(|| {
                let found = files::build_index(&roots, hidden);
                files::save_cache(&found);
                found
            })
        });

        let mut l = Launcher {
            pal,
            glass,
            views: vec![View::list(List::Home)],
            rows: rows::Rows::default(),
            chosen: 0,
            show_chosen: false,
            focus_first: true,
            menu: Menu::default(),
            question: None,
            notice: None,
            items: Vec::new(),
            apps: apps::load_apps(),
            usage: Usage::load(),
            copied: Vec::new(),
            only: None,
            snippets: Shelf::load(),
            bookmarks: Shelf::load(),
            emoji: Vec::new(),
            files: Vec::new(),
            files_ready: false,
            rates: calc::load_rates(),
            asked_for_rates: shot,
            chat: ai::load(),
            icons: apps::IconFinder::new(),
            files_slot: Some(files_slot),
            rates_slot: None,
            answer_slot: None,
            asked,
            opened_for: None,
            picture: picture.map(|path| Picture { path, asked: false }),
            frames: 0,
            started: Instant::now(),
            had_focus: false,
            left: None,
            interrupted: false,
            closing: false,
            height: start_height(&settings),
            dragged: false,
            screen,
            place_frames: PLACE_FRAMES,
            place_moves: PLACE_MOVES,
            settings,
        };
        l.collect_items();

        if shot {
            // Checks only: start with a tool open or something typed.
            let given = |name: &str| std::env::var(name).ok();
            if let Some(tool) = given("FORGEBAR_SHOT_TOOL").and_then(|id| items::TOOLS.iter().find(|t| t.id == id)) {
                l.use_tool(&cc.egui_ctx, tool.tool);
            }
            if let (Some(typed), Some(field)) = (given("FORGEBAR_SHOT_QUERY"), l.view_mut().typed_mut()) {
                *field = typed;
            }
            l.menu.open = given("FORGEBAR_SHOT_MENU").is_some();
        } else if !l.settings.first_run_done {
            l.first_run();
        }
        match start {
            Start::Item(key) => l.open_by_key(&cc.egui_ctx, key),
            Start::Problem(text) => l.say(text, false),
            Start::Home | Start::Picture(_) => {}
        }
        l
    }

    /// Show what a shortcut stands for. Pressing it again closes the window.
    fn open_by_key(&mut self, ctx: &egui::Context, key: String) {
        if self.opened_for.as_ref() == Some(&key) && !self.at_home() {
            self.close(ctx);
            return;
        }
        // Without the settings, so that tools left out of the search keep their shortcuts.
        let item = items::all(&Settings::default(), &self.apps, &self.bookmarks).into_iter().find(|i| i.key == key).or_else(|| items::file(key.strip_prefix("file:")?));
        let Some(item) = item else {
            self.say(format!("{} is gone, but still has a shortcut", items::fallback_name(&key)), false);
            return;
        };
        self.views.truncate(1);
        self.view_changed();
        self.opened_for = Some(key);
        // The first action is opening it, with a question first where that is due.
        if let Some(open) = self.item_actions(&item).into_iter().next() {
            self.start(ctx, open);
        }
    }

    /// Start with the computer, get into the app menu, and explain how it works.
    fn first_run(&mut self) {
        let at_login = self.settings.launch_at_login && !self.settings.autostart_written;
        let written = at_login && platform::set_launch_at_login(true).is_ok();
        Settings::update(|s| {
            s.first_run_done = true;
            s.autostart_written |= written;
        });
        let _ = platform::install_menu_entry();
        self.show(View::Help);
    }

    fn collect_items(&mut self) {
        self.items = items::all(&self.settings, &self.apps, &self.bookmarks);
    }

    fn view(&self) -> &View {
        &self.views[self.views.len() - 1]
    }

    fn view_mut(&mut self) -> &mut View {
        let last = self.views.len() - 1;
        &mut self.views[last]
    }

    fn at_home(&self) -> bool {
        self.views.len() == 1
    }

    fn list(&self) -> Option<List> {
        match self.view() {
            View::List { list, .. } => Some(*list),
            _ => None,
        }
    }

    fn show(&mut self, view: View) {
        self.views.push(view);
        self.view_changed();
    }

    fn back(&mut self) {
        if !self.at_home() {
            self.views.pop();
            self.view_changed();
        }
    }

    fn view_changed(&mut self) {
        self.chosen = 0;
        self.focus_first = true;
        self.menu = Menu::default();
        self.reload();
    }

    /// Read saved things again and rebuild the list.
    fn reload(&mut self) {
        match self.list() {
            Some(List::Clipboard) => self.copied = clipboard::history(self.settings.keep_days),
            Some(List::Snippets) => self.snippets = Shelf::load(),
            Some(List::Emoji) if self.emoji.is_empty() => self.emoji = emoji::all(),
            Some(List::Home | List::Bookmarks) => {
                self.bookmarks = Shelf::load();
                self.collect_items();
            }
            _ => {}
        }
        self.rows.outdated = true;
    }

    fn say(&mut self, text: impl Into<String>, good: bool) {
        self.notice = Some(Notice { text: text.into(), good, since: Instant::now() });
    }

    /// Most actions end by closing the window; if they fail, it stays open and says why.
    fn finish(&mut self, ctx: &egui::Context, result: Result<(), String>) {
        match result {
            Ok(()) => self.close(ctx),
            Err(e) => self.say(e, false),
        }
    }

    fn use_tool(&mut self, ctx: &egui::Context, tool: Tool) {
        match tool {
            Tool::Clipboard => {
                self.only = None;
                self.show(View::list(List::Clipboard));
            }
            Tool::Emoji => self.show(View::list(List::Emoji)),
            Tool::Files => self.show(View::list(List::Files)),
            Tool::Snippets => self.show(View::list(List::Snippets)),
            Tool::Bookmarks => self.show(View::list(List::Bookmarks)),
            Tool::Ask => self.show(View::Ask { typed: String::new() }),
            Tool::NewSnippet => self.show(View::Form(Form::new(FormKind::Snippet, None, &[]))),
            Tool::NewBookmark => self.show(View::Form(Form::new(FormKind::Bookmark, None, &[]))),
            Tool::ImportSnippets => self.show(View::Form(Form::new(FormKind::ImportSnippets, None, &[]))),
            Tool::ImportBookmarks => self.show(View::Form(Form::new(FormKind::ImportBookmarks, None, &[]))),
            Tool::Help => self.show(View::Help),
            Tool::Settings => {
                let started = platform::spawn_detached(&platform::self_exe(), &["--settings".to_string()]);
                self.finish(ctx, started.map_err(|e| e.to_string()));
            }
            Tool::ResetPosition => {
                self.settings = Settings::update(|s| (s.spot, s.dragged_to) = (Spot::Upper, None));
                self.dragged = false;
                self.screen = screens::for_launcher(&self.settings);
                (self.place_frames, self.place_moves) = (PLACE_FRAMES, PLACE_MOVES);
                self.say("The window is back above the center", true);
            }
            Tool::Power(power) => self.finish(ctx, platform::power(power)),
            Tool::Quit => {
                let _ = crate::ipc::send(&crate::ipc::daemon_socket(), "quit");
                self.close(ctx);
            }
        }
    }

    fn open_item(&mut self, ctx: &egui::Context, item: &Item) {
        self.usage.visit(&item.key);
        match (items::open_directly(item, &self.apps, &self.bookmarks), &item.kind) {
            (Some(opened), _) => self.finish(ctx, opened),
            (None, Kind::Tool(tool)) => self.use_tool(ctx, *tool),
            (None, Kind::Bookmark(id)) => {
                if let Some(bookmark) = self.bookmarks.get(*id).cloned() {
                    self.show(View::Fill { bookmark, typed: String::new() });
                }
            }
            (None, _) => {}
        }
    }

    /// Do what an action says, after asking when it cannot be undone.
    fn start(&mut self, ctx: &egui::Context, action: Action) {
        self.menu = Menu::default();
        if action.question.is_some() {
            self.question = Some(action);
        } else {
            self.run(ctx, action.run);
        }
    }

    fn run(&mut self, ctx: &egui::Context, what: Do) {
        match what {
            Do::Open(item) => self.open_item(ctx, &item),
            Do::Tool(tool) => self.use_tool(ctx, tool),
            Do::Visit(target) => self.finish(ctx, platform::open(&target)),
            Do::Reveal(path) => self.finish(ctx, platform::reveal(&path)),
            Do::Copy(text) => self.finish(ctx, daemon::copy(&text)),
            Do::Paste(text) => self.finish(ctx, daemon::paste(&text)),
            Do::PasteEmoji(symbol) => {
                self.usage.visit(&format!("emoji:{symbol}"));
                self.finish(ctx, daemon::paste(symbol));
            }
            Do::UseSnippet(id, paste) => {
                let shelf = Shelf::<Snippet>::update(|s| s.count_use(id));
                if let Some(s) = shelf.get(id) {
                    let text = s.content.filled(&clipboard::latest());
                    self.finish(ctx, if paste { daemon::paste(&text) } else { daemon::copy(&text) });
                }
            }
            Do::Forget(key) => {
                self.usage.forget(&key);
                self.reload();
                self.say("Forgotten", true);
            }
            Do::Search(text) => {
                self.views = vec![View::List { list: List::Home, typed: text }];
                self.view_changed();
            }
            Do::UpdateRates => {
                self.rates_slot = Some(in_background(calc::refresh_rates));
                self.say("Getting new exchange rates…", true);
            }
            Do::Only(sort) => {
                self.only = sort;
                self.chosen = 0;
                self.rows.outdated = true;
            }
            Do::New(which) => self.use_tool(ctx, if which == Which::Snippets { Tool::NewSnippet } else { Tool::NewBookmark }),
            Do::Change(which, id) => self.change_entry(which, id),
            Do::Pin(which, id) => {
                match which {
                    Which::Copied => drop(Shelf::<Copied>::update(|s| s.toggle_pin(id))),
                    Which::Snippets => drop(Shelf::<Snippet>::update(|s| s.toggle_pin(id))),
                    Which::Bookmarks => drop(Shelf::<Bookmark>::update(|s| s.toggle_pin(id))),
                }
                self.reload();
            }
            Do::Delete(which, id) => {
                match which {
                    Which::Copied => drop(Shelf::<Copied>::update(|s| s.remove(id))),
                    Which::Snippets => drop(Shelf::<Snippet>::update(|s| s.remove(id))),
                    Which::Bookmarks => {
                        Shelf::<Bookmark>::update(|s| s.remove(id));
                        self.usage.forget(&format!("bookmark:{id}"));
                    }
                }
                self.reload();
                self.say("Deleted", true);
            }
            Do::Clear(which) => {
                match which {
                    Which::Copied => drop(Shelf::<Copied>::update(|s| s.entries.retain(|e| e.pinned))),
                    Which::Snippets => drop(Shelf::<Snippet>::update(|s| s.entries.clear())),
                    Which::Bookmarks => drop(Shelf::<Bookmark>::update(|s| s.entries.clear())),
                }
                self.reload();
                self.say("All deleted", true);
            }
            Do::PinEmoji(symbol) => {
                self.settings = Settings::update(|s| match s.pinned_emoji.iter().position(|p| p == symbol) {
                    Some(i) => drop(s.pinned_emoji.remove(i)),
                    None => s.pinned_emoji.push(symbol.into()),
                });
                self.rows.outdated = true;
            }
            Do::Trash(path) => self.trash(&path),
            Do::Save => self.save_form(),
            Do::Fill => {
                if let View::Fill { bookmark, typed } = self.view() {
                    let opened = bookmark.open(typed);
                    self.finish(ctx, opened);
                }
            }
            Do::Ask(question) => {
                if !matches!(self.view(), View::Ask { .. }) {
                    self.show(View::Ask { typed: String::new() });
                }
                self.ask(question);
            }
            Do::Shortcut(key) => {
                let args = ["--settings", "--shortcut", &key].map(String::from);
                let started = platform::spawn_detached(&platform::self_exe(), &args);
                self.finish(ctx, started.map_err(|e| e.to_string()));
            }
            Do::NewChat => {
                self.chat = ai::Chat::default();
                ai::save(&self.chat);
            }
        }
    }

    fn change_entry(&mut self, which: Which, id: u64) {
        let form = match which {
            Which::Snippets => self.snippets.get(id).map(|e| Form::new(FormKind::Snippet, Some(id), &[&e.content.name, &e.content.text, &e.content.keyword])),
            Which::Bookmarks => self.bookmarks.get(id).map(|e| Form::new(FormKind::Bookmark, Some(id), &[&e.content.name, &e.content.link])),
            Which::Copied => None,
        };
        if let Some(form) = form {
            self.show(View::Form(form));
        }
    }

    fn trash(&mut self, path: &Path) {
        match files::trash(path) {
            Ok(()) => {
                let gone = path.to_string_lossy();
                self.files.retain(|f| f.trim_end_matches('/') != gone);
                self.rows.outdated = true;
                self.say("Moved to the trash", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn save_form(&mut self) {
        let View::Form(form) = self.view_mut() else { return };
        match form.save() {
            Ok(done) => {
                self.back();
                self.say(done, true);
            }
            Err(e) => form.error = e,
        }
    }

    fn ask(&mut self, question: String) {
        if self.answer_slot.is_some() || question.trim().is_empty() {
            return;
        }
        if let Some(typed) = self.view_mut().typed_mut() {
            typed.clear();
        }
        self.chat.messages.push(ai::Message { role: "user".into(), content: question.trim().into() });
        ai::save(&self.chat);
        let (service, messages) = (self.settings.ai.clone(), self.chat.messages.clone());
        self.answer_slot = Some(in_background(move || ai::ask(&service, &messages)));
    }

    /// Get new exchange rates when money is converted and the saved ones are old. Not before:
    /// the service would learn when this computer is in use.
    fn want_rates(&mut self) {
        let View::List { list: List::Home, typed } = self.view() else { return };
        if !self.asked_for_rates && calc::asks_for_money(typed) {
            self.asked_for_rates = true;
            if calc::rates_stale(&self.rates) {
                self.rates_slot = Some(in_background(calc::refresh_rates));
            }
        }
    }

    /// Pick up what background threads finished.
    fn collect(&mut self, ctx: &egui::Context) {
        if let Some(found) = take(&mut self.files_slot) {
            self.files = found;
            self.files_ready = true;
            self.rows.outdated = true;
        }
        match take(&mut self.rates_slot) {
            Some(Ok(rates)) => {
                self.rates = rates;
                self.rows.outdated = true;
            }
            Some(Err(e)) => self.say(e, false),
            None => {}
        }
        if let Some(answer) = take(&mut self.answer_slot) {
            let content = answer.unwrap_or_else(|e| format!("No answer: {e}"));
            self.chat.messages.push(ai::Message { role: "assistant".into(), content });
            ai::save(&self.chat);
        }
        if self.files_slot.is_some() || self.rates_slot.is_some() || self.answer_slot.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    // ------------------------------------------------------------ window

    /// Move the window to its spot if the window system put it elsewhere.
    fn keep_place(&mut self, ctx: &egui::Context) {
        if self.picture.is_some() || self.dragged || self.place_frames == 0 || self.place_moves == 0 {
            return;
        }
        self.place_frames -= 1;
        ctx.request_repaint();
        let (Some(screen), Some(now)) = (&self.screen, ctx.input(|i| i.viewport().outer_rect)) else { return };
        let ppp = screens::window_unit(ctx.pixels_per_point());
        // Windows scales each screen by itself; elsewhere the window's own scale is the exact one.
        let unit = if cfg!(windows) { screen.unit } else { ppp };
        let want = screens::place(screen.rect, unit, self.settings.spot, self.settings.dragged_to).to_vec2() / ppp;
        if (now.min.to_vec2() - want).length() > 1.5 && self.place_frames.is_multiple_of(5) {
            self.place_moves -= 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(want.to_pos2()));
        }
    }

    fn close(&mut self, ctx: &egui::Context) {
        if self.closing {
            return;
        }
        self.closing = true;
        if self.dragged && self.settings.spot == Spot::Dragged {
            let unit = screens::window_unit(ctx.pixels_per_point());
            let corner = ctx.input(|i| i.viewport().outer_rect).map(|r| (r.min.to_vec2() * unit).to_pos2());
            if let Some(at) = corner.and_then(|c| screens::offset_on_screen(&platform::screens(), c, unit)) {
                Settings::update(|s| s.dragged_to = Some(at));
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn close_when_left(&mut self, ctx: &egui::Context) {
        match ctx.input(|i| i.viewport().focused) {
            Some(true) => {
                self.had_focus = true;
                self.left = None;
            }
            Some(false) if self.had_focus && self.started.elapsed() > Duration::from_millis(300) && self.answer_slot.is_none() => {
                let left = *self.left.get_or_insert_with(Instant::now);
                // A permission question from the system is not the person leaving.
                let asking = platform::system_is_asking();
                self.interrupted |= asking;
                if asking || left.elapsed() < platform::LEAVE_DELAY {
                    ctx.request_repaint_after(Duration::from_millis(100));
                } else if std::mem::take(&mut self.interrupted) {
                    self.left = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.request_repaint_after(Duration::from_millis(100));
                } else {
                    self.close(ctx);
                }
            }
            _ => {}
        }
        if self.frames == 2 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn fit_height(&mut self, ctx: &egui::Context) {
        let only_search = self.settings.compact_mode && self.at_home() && self.view().typed().is_empty();
        let want = if only_search { theme::SEARCH_H } else { theme::WINDOW_H };
        if want != self.height {
            self.height = want;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(theme::WINDOW_W, want)));
        }
    }

    // ------------------------------------------------------------ keys

    fn handle_keys(&mut self, ctx: &egui::Context, actions: &[Action]) {
        let plain = |key| actions::Keys::plain(key).take(ctx);
        if self.question.is_some() {
            if plain(Key::Escape) {
                self.question = None;
            } else if plain(Key::Enter) {
                if let Some(action) = self.question.take() {
                    self.run(ctx, action.run);
                }
            }
            take_text(ctx);
            return;
        }
        let in_form = matches!(self.view(), View::Form(_));
        // In a form, Tab goes to the next field.
        if (!in_form && plain(Key::Tab)) || actions::Keys::with_main(Key::K).take(ctx) {
            self.toggle_menu(actions);
            return;
        }
        if self.menu.open {
            self.handle_menu_keys(ctx, actions);
            return;
        }
        if plain(Key::Escape) {
            if self.at_home() {
                self.close(ctx);
            } else {
                self.back();
            }
            return;
        }
        if actions::Keys::with_main(Key::Comma).take(ctx) {
            self.use_tool(ctx, Tool::Settings);
            return;
        }
        if self.list().is_some() {
            if !self.at_home() && self.view().typed().is_empty() && plain(Key::Backspace) {
                self.back();
                return;
            }
            let grid = self.rows.columns > 1;
            for (key, along, down) in [(Key::ArrowDown, 0, 1), (Key::ArrowUp, 0, -1), (Key::ArrowRight, 1, 0), (Key::ArrowLeft, -1, 0)] {
                if (grid || along == 0) && plain(key) {
                    self.chosen = self.rows.step(self.chosen, along, down);
                    self.show_chosen = true;
                }
            }
        }
        self.handle_shortcuts(ctx, actions, 0);
    }

    /// Start the action whose keys were pressed, if they hold at least `held` modifiers.
    fn handle_shortcuts(&mut self, ctx: &egui::Context, actions: &[Action], held: u8) -> bool {
        let empty = self.view().typed().is_empty();
        // Longer combinations first, so Ctrl+Shift+C is never taken for Ctrl+C.
        let mut by_length: Vec<_> = actions.iter().filter_map(|a| Some((a.keys?, a))).filter(|(k, _)| k.modifiers() >= held).collect();
        by_length.sort_by_key(|(k, _)| std::cmp::Reverse(k.modifiers()));
        let Some((_, action)) = by_length.into_iter().find(|(k, _)| k.take(ctx) || (empty && k.take_as_delete(ctx))) else { return false };
        self.start(ctx, action.clone());
        true
    }

    fn toggle_menu(&mut self, actions: &[Action]) {
        self.menu = Menu { open: !self.menu.open && !actions.is_empty(), ..Menu::default() };
    }

    fn handle_menu_keys(&mut self, ctx: &egui::Context, actions: &[Action]) {
        // The menu shows the shortcuts, so they work in it too. Plain Enter picks a line.
        if self.handle_shortcuts(ctx, actions, 1) {
            return;
        }
        let plain = |key| actions::Keys::plain(key).take(ctx);
        let typed = take_text(ctx);
        if !typed.is_empty() {
            self.menu.typed.push_str(&typed);
            self.menu.at = 0;
        }
        if plain(Key::Backspace) {
            self.menu.typed.pop();
            self.menu.at = 0;
        }
        let shown = actions::matching(actions, &self.menu.typed);
        if plain(Key::Escape) {
            self.menu.open = false;
        } else if plain(Key::ArrowDown) {
            self.menu.at = (self.menu.at + 1).min(shown.len().saturating_sub(1));
        } else if plain(Key::ArrowUp) {
            self.menu.at = self.menu.at.saturating_sub(1);
        } else if plain(Key::Enter) {
            if let Some(action) = shown.get(self.menu.at) {
                self.start(ctx, (*action).clone());
            }
        }
    }
}

/// Take what was typed out of this frame, so the search field does not get it.
fn take_text(ctx: &egui::Context) -> String {
    let mut text = String::new();
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Text(t) => {
                text.push_str(t);
                false
            }
            _ => true,
        })
    });
    text
}

impl eframe::App for Launcher {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.picture.is_some() {
            self.pal.window.to_normalized_gamma_f32()
        } else {
            [0.0; 4]
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;
        self.collect(ctx);
        while let Ok(asked) = self.asked.try_recv() {
            match asked {
                Asked::Close => self.close(ctx),
                Asked::Open(key) => self.open_by_key(ctx, key),
            }
        }
        match &mut self.picture {
            Some(p) => ui::save_picture(ctx, &p.path, self.frames, &mut p.asked),
            None => self.close_when_left(ctx),
        }
        self.keep_place(ctx);
        self.fit_height(ctx);
        match self.notice.as_ref().map(|n| n.since.elapsed()) {
            Some(age) if age > NOTICE_TIME => self.notice = None,
            Some(age) => ctx.request_repaint_after(NOTICE_TIME - age),
            None => {}
        }

        self.build_rows(ctx);
        self.want_rates();
        let actions = self.actions();
        self.handle_keys(ctx, &actions);
        self.build_rows(ctx);
        let actions = self.actions();
        self.draw(ctx, &actions);
    }
}
