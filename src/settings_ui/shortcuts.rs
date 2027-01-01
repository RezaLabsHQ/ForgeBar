//! Settings > Shortcuts: which keys open ForgeBar and anything it lists.

use super::SettingsApp;
use crate::daemon::{self, Keys};
use crate::hotkey::{Combo, Report, Shortcuts, OPEN};
use crate::items::{self, Icon, Item};
use crate::theme::{self, Palette};
use crate::zones::ITEM;
use crate::{apps, platform, search, settings::Settings, ui};
use eframe::egui::{self, Align2, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const FIELD: Vec2 = Vec2::new(190.0, 28.0);
const ROW_H: f32 = 52.0;
/// How many things the search offers.
const OFFERS: usize = 6;
/// Recording stops by itself before the helper takes the keys back.
const LONGEST: Duration = Duration::from_secs(18);

/// Waiting for the person to press the keys for one item.
struct Recording {
    item: String,
    since: Instant,
    had_focus: bool,
}

enum News {
    Items(Vec<Item>),
    Report(Result<Report, String>),
}

/// What was asked for on a key field or its button.
pub enum Ask {
    Record,
    Remove,
    Use(Combo),
}

/// The state both pages with key fields share.
pub struct KeyState {
    pub items: Vec<Item>,
    icons: apps::IconFinder,
    typed: String,
    recording: Option<Recording>,
    /// Why the keys just pressed cannot be used.
    trouble: &'static str,
    pub report: Report,
    /// What the shortcuts were before the last change.
    pub undo: Option<Shortcuts>,
    requests: mpsc::Sender<Keys>,
    news: mpsc::Receiver<News>,
}

impl KeyState {
    /// `quiet` leaves the helper alone: a picture of the window must not change anything.
    pub fn new(ctx: &egui::Context, settings: &Settings, quiet: bool) -> KeyState {
        let (requests, orders) = mpsc::channel::<Keys>();
        let (tell, news) = mpsc::channel();
        let (ctx, settings) = (ctx.clone(), settings.clone());
        // One thread in the order asked: letting go of the keys must never overtake taking them.
        std::thread::spawn(move || {
            let _ = tell.send(News::Items(items::everything(&settings)));
            ctx.request_repaint();
            while let Ok(keys) = orders.recv() {
                let report = News::Report(daemon::shortcuts(keys));
                if matches!(keys, Keys::Pause) {
                    continue;
                }
                let _ = tell.send(report);
                ctx.request_repaint();
            }
        });
        if !quiet {
            let _ = requests.send(Keys::Check);
        }
        KeyState { items: Vec::new(), icons: apps::IconFinder::new(), typed: String::new(), recording: None, trouble: "", report: Report::default(), undo: None, requests, news }
    }

    /// Whether the keys of `item` are being recorded now.
    pub fn is_recording(&self, item: &str) -> bool {
        self.recording.as_ref().is_some_and(|r| r.item == item)
    }

    /// The loaded icons, for drawing while the rest of this is in use.
    pub fn take_icons(&mut self) -> apps::IconFinder {
        std::mem::replace(&mut self.icons, apps::IconFinder::new())
    }

    pub fn give_icons(&mut self, icons: apps::IconFinder) {
        self.icons = icons;
    }

    fn name(&self, item: &str) -> String {
        if item == OPEN {
            return crate::APP_NAME.into();
        }
        self.items.iter().find(|i| i.key == item).map_or_else(|| items::fallback_name(item), |i| i.name.clone())
    }
}

impl SettingsApp {
    /// Start waiting for the keys of `item`.
    pub(super) fn record(&mut self, item: &str) {
        self.keys.trouble = "";
        self.keys.recording = Some(Recording { item: item.into(), since: Instant::now(), had_focus: false });
        let _ = self.keys.requests.send(Keys::Pause);
    }

    fn stop_recording(&mut self) {
        if self.keys.recording.take().is_some() {
            self.keys.trouble = "";
            let _ = self.keys.requests.send(Keys::Check);
        }
    }

    /// Before the window closes: the helper must listen again.
    pub(super) fn keys_exit(&mut self) {
        if self.keys.recording.take().is_some() {
            let _ = daemon::shortcuts(Keys::Check);
        }
    }

    /// Read what the helper said and the keys being recorded. Comes before everything else
    /// in a frame, so a recorded key does nothing besides.
    pub(super) fn poll_keys(&mut self, ctx: &egui::Context) {
        while let Ok(news) = self.keys.news.try_recv() {
            match news {
                News::Items(items) => self.keys.items = items,
                News::Report(Ok(report)) => self.keys.report = report,
                News::Report(Err(e)) => self.keys.report = Report { note: e, ..Report::default() },
            }
        }
        let Some(recording) = &mut self.keys.recording else { return };
        let focus = ctx.input(|i| i.viewport().focused).unwrap_or(false);
        let left = recording.had_focus && !focus;
        recording.had_focus |= focus;
        let item = recording.item.clone();
        if left || recording.since.elapsed() > LONGEST {
            self.stop_recording();
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let system = platform::system_key_held();
        let Some(combo) = Combo::pressed(ctx).map(|c| Combo { system: c.system || system, ..c }) else { return };
        let plain = !(combo.ctrl || combo.alt || combo.shift || combo.system);
        match (combo.key, combo.problem()) {
            (Key::Escape, _) => self.stop_recording(),
            (Key::Backspace | Key::Delete, _) if plain => {
                self.stop_recording();
                self.ask_keys(&item, Ask::Remove);
            }
            (_, Some(problem)) => self.keys.trouble = problem,
            (_, None) => {
                self.keys.recording = None;
                self.keys.trouble = "";
                self.ask_keys(&item, Ask::Use(combo));
            }
        }
    }

    /// Do what was asked on the field of `item`.
    pub(super) fn ask_keys(&mut self, item: &str, ask: Ask) {
        match ask {
            Ask::Record => self.record(item),
            Ask::Remove => {
                let before = self.s.shortcuts.clone();
                self.s.shortcuts.remove(item);
                self.use_shortcuts(before, format!("{} has no shortcut now", self.keys.name(item)));
            }
            Ask::Use(combo) => {
                let before = self.s.shortcuts.clone();
                let text = match self.s.shortcuts.set(item, combo) {
                    Some(owner) => format!("{} is on {} now. {} goes without a shortcut.", self.keys.name(item), combo.text(), self.keys.name(&owner)),
                    None => format!("{} is on {} now", self.keys.name(item), combo.text()),
                };
                self.use_shortcuts(before, text);
            }
        }
    }

    /// Save the changed shortcuts and have the helper use them.
    pub(super) fn use_shortcuts(&mut self, before: Shortcuts, text: String) {
        self.save();
        self.status = text;
        self.keys.undo = Some(before);
        let _ = self.keys.requests.send(Keys::Changed);
    }

    pub(super) fn undo_shortcuts(&mut self) {
        if let Some(before) = self.keys.undo.take() {
            self.s.shortcuts = before;
            self.save();
            self.status = "The shortcuts are back as they were".into();
            let _ = self.keys.requests.send(Keys::Changed);
        }
    }

    /// The box that shows the keys of `item` and records new ones when it is clicked.
    pub(super) fn key_field(&self, ui: &mut egui::Ui, item: &str) -> Option<Ask> {
        let pal = &self.pal;
        let combo = self.s.shortcuts.get(item);
        let recording = self.keys.is_recording(item);
        let (r, resp) = ui.allocate_exact_size(FIELD, Sense::click());
        let name = self.keys.name(item);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, combo.map_or(format!("Choose keys for {name}"), |c| format!("Keys for {name}: {}", c.text()))));
        let line = if recording { Stroke::new(1.5_f32, pal.accent) } else { Stroke::NONE };
        ui.painter().rect(r, 8.0, pal.fg_a(if resp.hovered() || recording { 0.13 } else { 0.07 }), line, egui::StrokeKind::Inside);
        match (recording, combo) {
            (true, _) => drop(ui.painter().text(r.center(), Align2::CENTER_CENTER, "Press the keys…", ui::font(theme::FONT_MD), pal.text())),
            (false, None) => drop(ui.painter().text(r.center(), Align2::CENTER_CENTER, "Choose keys", ui::font(theme::FONT_MD), pal.text2())),
            (false, Some(combo)) => {
                let labels = combo.labels();
                let end = r.center().x + ui::keycaps_width(ui, &labels) / 2.0;
                ui::keycaps(ui, ui.painter(), Pos2::new(end, r.center().y), &labels, pal, false);
            }
        }
        if recording {
            // Tab, the arrows and Escape are for the recording, not for moving around the page.
            resp.request_focus();
            let all = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, all));
            return None;
        }
        ui::focus_ring(ui, &resp, r, 8.0, pal);
        resp.clicked().then_some(Ask::Record)
    }

    /// What to say under the name of `item`: a problem with its keys, or nothing.
    pub(super) fn key_trouble(&self, item: &str) -> Option<&str> {
        if self.keys.is_recording(item) {
            return Some(if self.keys.trouble.is_empty() { "Esc stops, Backspace removes the shortcut" } else { self.keys.trouble });
        }
        self.s.shortcuts.get(item)?;
        self.keys.report.problems.get(item).map(String::as_str)
    }

    /// The button for desktops that want to be asked first.
    pub(super) fn key_setup(&mut self, ui: &mut egui::Ui) {
        if self.keys.report.needs_setup {
            ui.add_space(12.0);
            if ui.button("Turn the shortcuts on in GNOME").clicked() {
                self.status = "Setting up the shortcuts…".into();
                let _ = self.keys.requests.send(Keys::Changed);
            }
        }
        if !self.keys.report.note.is_empty() {
            ui.add_space(12.0);
            self.note(ui, &self.keys.report.note);
        }
    }

    pub(super) fn shortcuts(&mut self, ui: &mut egui::Ui) {
        let mut asked: Option<(String, Ask)> = None;
        let default = Shortcuts::default().get(OPEN);
        self.group(ui, "ForgeBar", |ui| {
            let help = self.key_trouble(OPEN).unwrap_or("Opens the search from any app, and closes it again");
            let changed = self.s.shortcuts.get(OPEN) != default;
            self.row(ui, "Open ForgeBar", help, FIELD.x + if changed { 90.0 } else { 0.0 }, |ui| {
                if let (true, Some(default)) = (changed, default) {
                    if ui.button("Reset").on_hover_text(format!("Back to {}", default.text())).clicked() {
                        asked = Some((OPEN.into(), Ask::Use(default)));
                    }
                }
                asked = self.key_field(ui, OPEN).map(|ask| (OPEN.into(), ask)).or(asked.take());
            });
        });

        let mut typed = std::mem::take(&mut self.keys.typed);
        let mut icons = self.keys.take_icons();
        // Recording for something new shows it in the list before it has keys.
        let fresh = self.keys.recording.as_ref().map(|r| r.item.as_str()).filter(|i| self.s.shortcuts.get(i).is_none());
        let listed: Vec<String> = fresh.into_iter().chain(self.s.shortcuts.iter().map(|(item, _)| item)).filter(|i| *i != OPEN && !i.starts_with(ITEM)).map(String::from).collect();
        self.group(ui, "Apps and everything else", |ui| {
            ui.add_space(12.0);
            let hint = "Find an app, bookmark, tool or system setting";
            ui.add(ui::field(&mut typed).hint_text(hint).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            let offers: Vec<&Item> = search::find(&typed, &self.keys.items, |_| 0.0).into_iter().filter(|i| !listed.contains(&i.key) && !i.key.starts_with(ITEM)).take(OFFERS).collect();
            if !typed.trim().is_empty() {
                for item in &offers {
                    if item_row(ui, &item.icon, &item.name, item.label, false, &self.pal, &mut icons, |ui| ui.button("Choose keys").clicked()) {
                        asked = Some((item.key.clone(), Ask::Record));
                    }
                }
                if offers.is_empty() {
                    self.note(ui, "Nothing new with that name. Keys for windows are on the Windows page. For a file, find it in ForgeBar, press Tab and pick \"Set a shortcut\".");
                    ui.add_space(8.0);
                }
            } else if listed.is_empty() {
                self.note(ui, "No shortcuts yet. Find something above, then press the keys that should open it.");
                ui.add_space(8.0);
            }
            if typed.trim().is_empty() || !listed.is_empty() {
                for key in &listed {
                    let known = self.keys.items.iter().find(|i| i.key == *key);
                    let icon = known.map_or_else(|| fallback_icon(key), |i| i.icon.clone());
                    let trouble = self.key_trouble(key);
                    let gone = if key.starts_with("file:") || self.keys.items.is_empty() { "" } else { "Not on this computer any more" };
                    let detail = trouble.unwrap_or(known.map_or(gone, |i| i.label));
                    let bad = trouble.is_some_and(|t| self.keys.report.problems.get(key).is_some_and(|p| p == t));
                    item_row(ui, &icon, &self.keys.name(key), detail, bad, &self.pal, &mut icons, |ui| {
                        if ui.button("Remove").clicked() {
                            asked = Some((key.clone(), Ask::Remove));
                        }
                        asked = self.key_field(ui, key).map(|ask| (key.clone(), ask)).or(asked.take());
                    });
                }
            }
        });
        self.keys.typed = typed;
        self.keys.give_icons(icons);
        self.key_setup(ui);
        if let Some((item, ask)) = asked {
            if matches!(ask, Ask::Record) {
                self.keys.typed.clear();
            }
            self.ask_keys(&item, ask);
        }
    }
}

/// The icon of something that is not in the list: a file, or an app that is gone.
fn fallback_icon(key: &str) -> Icon {
    if key.starts_with("file:") {
        Icon::Document
    } else {
        Icon::Tile("app-window", "gray")
    }
}

/// Icon, name and a small line under it, with controls at the right edge.
#[allow(clippy::too_many_arguments)]
pub fn item_row<R>(ui: &mut egui::Ui, icon: &Icon, name: &str, detail: &str, bad: bool, pal: &Palette, icons: &mut apps::IconFinder, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let top = ui.cursor().top();
    let room = ui.available_width() - FIELD.x - 150.0;
    let color = if bad { pal.red } else { pal.text3() };
    // What is wrong with the keys may need more than one line.
    let under = (!detail.is_empty()).then(|| ui.painter().layout(detail.into(), ui::font(theme::FONT_SM), color, room));
    let text_h = 18.0 + under.as_ref().map_or(0.0, |u| u.size().y + 2.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H.max(text_h + 16.0)), Sense::hover());
    ui::hline(ui.painter(), r.left(), r.right(), top, pal.separator());
    let icon_r = Rect::from_center_size(Pos2::new(r.left() + 14.0, r.center().y), Vec2::splat(28.0));
    ui::icon(ui, ui.painter(), icon_r, icon, pal, icons);
    let (x, text_top) = (icon_r.right() + 12.0, r.center().y - text_h / 2.0);
    ui::text_left(ui, ui.painter(), Pos2::new(x, text_top + 9.0), name, theme::FONT_MD, pal.text(), room);
    if let Some(under) = under {
        ui.painter().galley(Pos2::new(x, text_top + 20.0), under, color);
    }
    let place = egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center));
    ui.allocate_new_ui(place, |ui| ui.push_id(name, add).inner).inner
}

/// The line at the bottom of the window, with a way back from the last change of keys.
pub fn status_line(ui: &mut egui::Ui, text: &str, can_undo: bool, pal: &Palette) -> bool {
    ui.horizontal(|ui| {
        let undo = can_undo && ui.button("Undo").clicked();
        ui.add(egui::Label::new(RichText::new(text).color(pal.text2())).wrap());
        undo
    })
    .inner
}
