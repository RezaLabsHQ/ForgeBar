//! Drawing the launcher.

use super::actions::{self, Action, Do, FILTERS};
use super::rows::{Line, Row, What};
use super::{Launcher, List, View};
use crate::calc::Sum;
use crate::clipboard::{parse_color, Sort};
use crate::hotkey::Combo;
use crate::items::{Icon, Kind};
use crate::theme::{self, Palette};
use crate::ui;
use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::path::PathBuf;

const EDGE: f32 = 20.0;
const ICON: f32 = 22.0;

/// How to open ForgeBar, with the keys chosen in the settings.
fn opening(keys: Option<Combo>) -> String {
    let start = match keys {
        Some(keys) => format!("Press {}.", keys.text()),
        None => "Choose keys for it in Settings > Shortcuts.".into(),
    };
    let desktop = if cfg!(any(windows, target_os = "macos")) { "" } else { " GNOME asks to turn them on there once." };
    format!("{start} This works while the helper runs; Settings > General can start it with your computer. Other keys, and keys for your apps, are in Settings > Shortcuts.{desktop}")
}
const ARRANGING: &str = if cfg!(windows) {
    "Type a place such as left half or next screen, or give places keys in Settings > Windows. There you can also turn on a bar for dragging windows to a place."
} else {
    "Drag a window to the top of the screen and let go on a place. Or type a place, such as left half or next screen, or give it keys in Settings > Windows."
};
const PASTING: &str = if cfg!(windows) {
    "Enter types Ctrl+V for you in the app you were using."
} else if cfg!(target_os = "macos") {
    "Return types ⌘V for you. macOS asks once for the Accessibility permission; without it, ForgeBar copies and you paste."
} else {
    "Enter pastes with xdotool, wtype or ydotool. Without one of them, ForgeBar copies and you press Ctrl+V."
};

/// What the mouse did to a row.
#[derive(Clone, Copy)]
enum Mouse {
    Choose,
    Start,
    Menu,
}

fn mouse_on(response: &egui::Response) -> Option<Mouse> {
    if response.double_clicked() {
        Some(Mouse::Start)
    } else if response.secondary_clicked() {
        Some(Mouse::Menu)
    } else {
        response.clicked().then_some(Mouse::Choose)
    }
}

impl Launcher {
    pub(super) fn draw(&mut self, ctx: &egui::Context, actions: &[Action]) {
        egui::CentralPanel::default().frame(egui::Frame::default()).show(ctx, |ui| {
            let window = ui.max_rect();
            self.draw_window(ui, window);
            let (search, rest) = window.split_top_bottom_at_y(window.top() + theme::SEARCH_H);
            self.draw_search(ui, search);
            if rest.height() < theme::BAR_H {
                return;
            }
            let (content, bar) = rest.split_top_bottom_at_y(rest.bottom() - theme::BAR_H);
            self.draw_content(ui, content);
            self.draw_bar(ui, bar, actions);
            if self.menu.open {
                self.draw_menu(ui, content, actions);
            }
            self.draw_question(ui, window);
        });
    }

    fn draw_window(&mut self, ui: &Ui, window: Rect) {
        if self.picture.is_some() {
            ui.painter().rect_filled(window, 0.0, self.pal.window);
            return;
        }
        let scale = ui.ctx().pixels_per_point();
        let px = |v: f32| (v * scale).round() as u32;
        self.glass.resize(px(window.width()), px(window.height()), px(self.pal.radius));
        ui.painter().rect(window, self.pal.radius, self.pal.glass(), Stroke::new(1.0_f32, self.pal.fg_a(0.16)), StrokeKind::Inside);
    }

    // ------------------------------------------------------------ search field

    fn draw_search(&mut self, ui: &mut Ui, area: Rect) {
        let pal = self.pal;
        let drag = ui.interact(area, ui.id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            self.dragged = true;
        }
        ui::hline(ui.painter(), area.left() + 1.0, area.right() - 1.0, area.bottom() - 0.5, pal.separator());

        let mut field = area.shrink2(Vec2::new(EDGE, 0.0));
        if !self.at_home() {
            let button = Rect::from_center_size(Pos2::new(area.left() + 28.0, area.center().y), Vec2::splat(28.0));
            let r = ui.interact(button, ui.id().with("back"), Sense::click());
            if r.hovered() {
                ui.painter().rect_filled(button, 8.0, pal.fg_a(0.1));
            }
            ui::arrow(ui.painter(), button.center(), 14.0, pal.text2(), true);
            if r.clicked() {
                self.back();
                return;
            }
            field.min.x = button.right() + 8.0;
        }
        if self.list() == Some(List::Clipboard) {
            let width = 290.0;
            let place = Rect::from_min_max(Pos2::new(field.right() - width, area.top()), field.max);
            let mut only = self.only;
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                if ui::segmented(ui, &mut only, &FILTERS, &pal) {
                    let ctx = ui.ctx().clone();
                    self.run(&ctx, Do::Only(only));
                }
            });
            field.max.x = place.left() - 8.0;
        }

        let busy = self.menu.open || self.question.is_some();
        let hint = self.view().hint();
        let Some(typed) = self.view_mut().typed_mut() else {
            ui::text_left(ui, ui.painter(), field.left_center() + Vec2::new(4.0, -1.0), self.view().title(), theme::FONT_LG, pal.text(), field.width());
            return;
        };
        let edit = egui::TextEdit::singleline(typed)
            .id(egui::Id::new("search"))
            .frame(false)
            .font(ui::font(theme::FONT_LG))
            .text_color(pal.text())
            .hint_text(RichText::new(hint).size(theme::FONT_LG).color(pal.text3()));
        let line = Rect::from_center_size(field.center(), Vec2::new(field.width(), 30.0));
        let response = ui.put(line, edit);
        if !busy && !response.has_focus() {
            response.request_focus();
        }
    }

    // ------------------------------------------------------------ views

    fn draw_content(&mut self, ui: &mut Ui, area: Rect) {
        match self.view() {
            View::List { list: List::Clipboard | List::Snippets, .. } => {
                let (left, right) = area.split_left_right_at_fraction(0.46);
                self.draw_list(ui, left);
                ui.painter().vline(right.left(), area.y_range(), Stroke::new(1.0_f32, self.pal.separator()));
                self.draw_detail(ui, right.shrink(EDGE));
            }
            View::List { .. } => self.draw_list(ui, area),
            View::Form(_) => self.draw_form(ui, area.shrink2(Vec2::new(EDGE, 16.0))),
            View::Fill { bookmark, .. } => {
                let text = ui::wrapped(ui, &bookmark.content.link, ui::mono(13.0), self.pal.text2(), area.width() - 2.0 * EDGE, 8);
                ui.painter().galley(area.min + Vec2::splat(EDGE), text, self.pal.text2());
            }
            View::Ask { .. } => self.draw_chat(ui, area.shrink2(Vec2::new(EDGE, 12.0))),
            View::Help => self.draw_help(ui, area.shrink2(Vec2::new(EDGE, 12.0))),
        }
    }

    fn draw_list(&mut self, ui: &mut Ui, area: Rect) {
        let pal = self.pal;
        if self.rows.all.is_empty() {
            let text = ui::wrapped(ui, self.rows.empty, ui::font(theme::FONT_MD), pal.text3(), area.width() - 2.0 * EDGE, 3);
            ui.painter().galley(area.center() - text.size() / 2.0, text, pal.text3());
            return;
        }
        let height = self.line_height();
        let show_chosen = std::mem::take(&mut self.show_chosen);
        let mut mouse = None;
        let place = egui::UiBuilder::new().max_rect(area);
        let salt = ("rows", self.list());
        ui.allocate_new_ui(place, |ui| {
            egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(theme::LIST_PAD);
                for line in &self.rows.lines {
                    let line_height = if matches!(line, Line::Title(_)) { theme::TITLE_H } else { height };
                    let (whole, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), line_height), Sense::hover());
                    let line_area = whole.shrink2(Vec2::new(theme::LIST_PAD, 0.0));
                    let range = match line {
                        Line::Title(title) => {
                            ui::text_left(ui, ui.painter(), Pos2::new(line_area.left() + theme::ROW_PAD, line_area.center().y), title, theme::FONT_SM, pal.text3(), line_area.width() - 2.0 * theme::ROW_PAD);
                            continue;
                        }
                        Line::Rows(range) => range.clone(),
                    };
                    let width = line_area.width() / self.rows.columns as f32;
                    for (column, i) in range.enumerate() {
                        let cell = Rect::from_min_size(line_area.min + Vec2::new(width * column as f32, 0.0), Vec2::new(width, line_height));
                        let chosen = i == self.chosen;
                        if chosen && show_chosen {
                            // The first row brings its title along.
                            let above = if i == 0 { theme::TITLE_H + theme::LIST_PAD } else { 0.0 };
                            ui.scroll_to_rect(Rect::from_min_max(cell.min - Vec2::new(0.0, above), cell.max), None);
                        }
                        if !ui.is_rect_visible(cell) {
                            continue;
                        }
                        let response = ui.interact(cell, ui.id().with(("row", i)), Sense::click());
                        mouse = mouse.or(mouse_on(&response).map(|m| (i, m)));
                        if chosen || response.hovered() {
                            let gap = if self.rows.columns > 1 { 2.0 } else { 0.0 };
                            ui.painter().rect_filled(cell.shrink(gap), pal.row_radius, if chosen { pal.selection() } else { pal.hover() });
                        }
                        let row = &self.rows.all[i];
                        match (&row.icon, &row.what) {
                            (_, What::Sum(sum)) => draw_sum(ui, cell, sum, &pal),
                            (Icon::Emoji(symbol), _) => {
                                ui::emoji(ui.painter(), cell.center() - Vec2::new(0.0, 8.0), 30.0, symbol, pal.text());
                                let name = ui::galley(ui, &row.name, ui::font(10.0), pal.text3(), cell.width() - 12.0);
                                ui.painter().galley(Pos2::new(cell.center().x - name.size().x / 2.0, cell.bottom() - 20.0), name, pal.text3());
                            }
                            _ => {
                                let keys = if let What::Item(item) = &row.what { self.settings.shortcuts.get(&item.key) } else { None };
                                draw_row(ui, cell, row, keys, &pal, &mut self.icons);
                            }
                        }
                    }
                }
                ui.add_space(theme::LIST_PAD);
            });
        });
        let Some((i, mouse)) = mouse else { return };
        self.chosen = i;
        match mouse {
            Mouse::Choose => {}
            Mouse::Menu => self.menu.open = true,
            Mouse::Start => {
                if let Some(action) = self.actions().into_iter().next() {
                    let ctx = ui.ctx().clone();
                    self.start(&ctx, action);
                }
            }
        }
    }

    /// The chosen clipboard entry or snippet in full, with a line about it underneath.
    fn draw_detail(&self, ui: &Ui, area: Rect) {
        let pal = &self.pal;
        let times = |n: u32| match n {
            1 => "once".to_string(),
            2 => "twice".to_string(),
            n => format!("{n} times"),
        };
        let (text, about) = match self.rows.get(self.chosen).map(|r| &r.what) {
            Some(What::Copied(e)) => {
                let letters = e.content.text.chars().count();
                let size = if e.content.sort == Sort::Text { format!(", {letters} character{}", if letters == 1 { "" } else { "s" }) } else { String::new() };
                (&e.content.text, format!("{}{size}. Copied {}{} {}.", e.content.sort.name(), times(e.uses), if e.uses == 1 { "," } else { ", last" }, ui::moment(e.touched)))
            }
            Some(What::Snippet(e)) => {
                let used = if e.uses == 0 { "Not used yet".to_string() } else { format!("Used {}", times(e.uses)) };
                (&e.content.text, format!("{used}, changed {}.", ui::moment(e.touched)))
            }
            _ => return,
        };
        let about = ui::wrapped(ui, &about, ui::font(theme::FONT_SM), pal.text3(), area.width(), 2);
        let top_of_about = area.bottom() - about.size().y;
        ui.painter().galley(Pos2::new(area.left(), top_of_about), about, pal.text3());
        let body = Rect::from_min_max(area.min, Pos2::new(area.right(), top_of_about - 12.0));
        if let Some([r, g, b]) = parse_color(text) {
            let (swatch, name) = body.split_top_bottom_at_y(body.bottom() - 32.0);
            ui.painter().rect_filled(swatch, 10.0, Color32::from_rgb(r, g, b));
            ui::text_left(ui, ui.painter(), name.left_center() + Vec2::new(0.0, 4.0), text.trim(), theme::FONT_MD, pal.text(), name.width());
            return;
        }
        let lines = (body.height() / 19.0).max(1.0) as usize;
        let text = ui::wrapped(ui, text, ui::mono(13.0), pal.text(), body.width(), lines);
        ui.painter().galley(body.min, text, pal.text());
    }

    fn draw_form(&mut self, ui: &mut Ui, area: Rect) {
        let pal = self.pal;
        let focus_first = std::mem::take(&mut self.focus_first);
        let dropped: Option<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        let View::Form(form) = self.view_mut() else { return };
        if let (Some(file), [field]) = (dropped, form.fields.as_mut_slice()) {
            field.value = file.to_string_lossy().into();
        }
        let small = |text: &str, color| egui::Label::new(RichText::new(text).size(theme::FONT_SM).color(color)).wrap();
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (i, field) in form.fields.iter_mut().enumerate() {
                let label = ui.label(RichText::new(field.label).color(pal.text2()));
                let edit = if field.tall { egui::TextEdit::multiline(&mut field.value).margin(ui::FIELD_MARGIN).desired_rows(5) } else { ui::field(&mut field.value) };
                let response = ui.add(edit.hint_text(field.hint).desired_width(f32::INFINITY)).labelled_by(label.id);
                if i == 0 && focus_first {
                    response.request_focus();
                }
                if !field.note.is_empty() {
                    ui.add(small(field.note, pal.text3()));
                }
                ui.add_space(6.0);
            }
            if !form.error.is_empty() {
                ui.add(small(&form.error, pal.red));
            }
        });
    }

    fn draw_chat(&self, ui: &mut Ui, area: Rect) {
        let pal = self.pal;
        let text = |text: &str, color| egui::Label::new(RichText::new(text).color(color)).wrap();
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(area), |ui| {
            egui::ScrollArea::vertical().id_salt("chat").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                if self.chat.messages.is_empty() {
                    let hint = if crate::secrets::has_key(&self.settings.ai) {
                        "Type a question above and press Enter."
                    } else {
                        "This needs an AI service. Add its address and your key in Settings > AI."
                    };
                    ui.add(text(hint, pal.text3()));
                }
                for message in &self.chat.messages {
                    let (who, color) = if message.role == "user" { ("You", pal.text3()) } else { ("Answer", pal.accent) };
                    ui.label(RichText::new(who).size(theme::FONT_SM).color(color));
                    ui.add(text(&message.content, pal.text()));
                    ui.add_space(12.0);
                }
                if self.answer_slot.is_some() {
                    ui.add(text("Waiting for an answer…", pal.text3()));
                }
            });
        });
    }

    fn draw_help(&self, ui: &mut Ui, area: Rect) {
        let pal = self.pal;
        let opening = opening(self.settings.shortcuts.get(crate::hotkey::OPEN));
        let topics = [
            ("Open it", opening.as_str()),
            ("Find things", "Type part of a name to find apps, tools, bookmarks, system settings and files. What you use often moves up."),
            ("Calculate", "Type a sum or a conversion, such as 20% of 80, 10 km in miles or 100 usd to eur."),
            ("Do more", if cfg!(target_os = "macos") { "Return does the main thing. Tab or ⌘K shows what else you can do. Escape goes back." } else { "Enter does the main thing. Tab or Ctrl+K shows what else you can do. Escape goes back." }),
            ("Open apps without searching", "Choose an app, press Tab and pick \"Set a shortcut\". Its keys then work from anywhere."),
            ("Arrange windows", ARRANGING),
            ("Paste", PASTING),
            ("Clipboard", "Everything you copy is kept on this computer. Settings > Features says for how long, or turns it off."),
            ("Snippets and bookmarks", "Save text and links you use again and again. A bookmark with {query} in it asks for text first."),
        ];
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(area), |ui| {
            egui::ScrollArea::vertical().id_salt("help").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                // Some desktops do not let us move windows.
                let can_arrange = self.items.iter().any(|i| matches!(i.kind, Kind::Place(_)));
                for (title, text) in topics.into_iter().filter(|(_, text)| can_arrange || *text != ARRANGING) {
                    ui.label(RichText::new(title).font(ui::medium(theme::FONT_MD)).color(pal.text()));
                    ui.add(egui::Label::new(RichText::new(text).color(pal.text2())).wrap());
                    ui.add_space(10.0);
                }
                ui.label(RichText::new(format!("{} {} by {}", crate::APP_NAME, crate::VERSION, crate::PUBLISHER)).size(theme::FONT_SM).color(pal.text3()));
            });
        });
    }

    // ------------------------------------------------------------ bar, menu and question

    /// The keys that work now on the left, where you are on the right.
    fn draw_bar(&mut self, ui: &mut Ui, area: Rect, actions: &[Action]) {
        let pal = self.pal;
        let corner = if self.picture.is_some() { 0 } else { (pal.radius - 1.0).max(0.0) as u8 };
        let inside = Rect::from_min_max(area.min + Vec2::new(1.0, 0.0), area.max - Vec2::splat(1.0));
        ui.painter().rect_filled(inside, CornerRadius { nw: 0, ne: 0, sw: corner, se: corner }, pal.surface());
        ui::hline(ui.painter(), inside.left(), inside.right(), area.top(), pal.separator());

        let mut x = area.left() + EDGE - 6.0;
        if let Some(main) = actions.first() {
            let keys = main.keys.map(|k| k.labels()).unwrap_or_default();
            if hint_button(ui, &mut x, area, &keys, &main.name, true, &pal) {
                let ctx = ui.ctx().clone();
                self.start(&ctx, main.clone());
            }
        }
        if actions.len() > 1 && !matches!(self.view(), View::Form(_)) && hint_button(ui, &mut x, area, &["Tab".to_string()], "More", false, &pal) {
            self.toggle_menu(actions);
        }

        let mark = Rect::from_center_size(Pos2::new(area.right() - EDGE - 1.0, area.center().y), Vec2::splat(18.0));
        let before_mark = Pos2::new(mark.left() - 10.0, area.center().y);
        let room = before_mark.x - x - 8.0;
        match &self.notice {
            Some(n) => {
                ui.painter().circle_filled(mark.center(), 4.0, if n.good { pal.green } else { pal.red });
                ui::text_right(ui, ui.painter(), before_mark, &n.text, theme::FONT_MD, pal.text(), room);
            }
            None => {
                crate::logo::paint(ui.painter(), mark);
                ui::text_right(ui, ui.painter(), before_mark, self.view().title(), theme::FONT_MD, pal.text3(), room);
            }
        }
    }

    fn draw_menu(&mut self, ui: &mut Ui, content: Rect, actions: &[Action]) {
        const ROW: f32 = 34.0;
        const FIELD: f32 = 40.0;
        let pal = self.pal;
        let shown = actions::matching(actions, &self.menu.typed);
        let size = Vec2::new(340.0, (FIELD + 12.0 + ROW * shown.len().max(1) as f32).min(content.height() - 16.0));
        let panel = Rect::from_min_size(Pos2::new(content.left() + 8.0, content.bottom() - size.y - 8.0), size);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("menu")));
        ui.interact(panel, ui.id().with("menu"), Sense::click());
        painter.rect(panel, 12.0, pal.panel(), Stroke::new(1.0_f32, pal.fg_a(0.16)), StrokeKind::Outside);
        let (field, list) = panel.split_top_bottom_at_y(panel.top() + FIELD);
        let (text, color) = if self.menu.typed.is_empty() { ("What do you want to do?", pal.text3()) } else { (self.menu.typed.as_str(), pal.text()) };
        ui::text_left(ui, &painter, field.left_center() + Vec2::new(16.0, 0.0), text, theme::FONT_MD, color, field.width() - 32.0);
        ui::hline(&painter, field.left(), field.right(), field.bottom(), pal.separator());

        let mut started = None;
        // Long menus scroll by whole rows, just enough to show the chosen one.
        let fits = ((list.height() - 12.0) / ROW).max(1.0) as usize;
        let first = (self.menu.at + 1).saturating_sub(fits);
        for (line, (i, action)) in shown.iter().enumerate().skip(first).take(fits).enumerate() {
            let row = Rect::from_min_size(list.min + Vec2::new(6.0, 6.0 + ROW * line as f32), Vec2::new(list.width() - 12.0, ROW));
            let response = ui.interact(row, ui.id().with(("menu", i)), Sense::click());
            if i == self.menu.at || response.hovered() {
                painter.rect_filled(row, 8.0, if i == self.menu.at { pal.selection() } else { pal.hover() });
            }
            let keys = action.keys.map_or(0.0, |k| ui::keycaps(ui, &painter, row.right_center() - Vec2::new(8.0, 0.0), &k.labels(), &pal, false));
            ui::text_left(ui, &painter, row.left_center() + Vec2::new(10.0, 0.0), &action.name, theme::FONT_MD, pal.text(), row.width() - keys - 28.0);
            if response.clicked() {
                started = Some((*action).clone());
            }
        }
        if let Some(action) = started {
            let ctx = ui.ctx().clone();
            self.start(&ctx, action);
        }
    }

    fn draw_question(&mut self, ui: &mut Ui, window: Rect) {
        let pal = self.pal;
        let Some((question, name)) = self.question.as_ref().and_then(|a| Some((a.question.clone()?, a.name.clone()))) else { return };
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("question")));
        ui.interact(window, ui.id().with("shade"), Sense::click());
        painter.rect_filled(window, pal.radius, Color32::from_black_alpha(120));
        let panel = Rect::from_center_size(window.center(), Vec2::new(380.0, 156.0));
        painter.rect(panel, 14.0, pal.panel(), Stroke::new(1.0_f32, pal.fg_a(0.16)), StrokeKind::Outside);
        let inner = panel.shrink(20.0);
        let title = ui::galley(ui, &question.title, ui::medium(theme::FONT_LG), pal.text(), inner.width());
        painter.galley(inner.min, title, pal.text());
        let text = ui::wrapped(ui, question.text, ui::font(theme::FONT_MD), pal.text2(), inner.width(), 2);
        painter.galley(inner.min + Vec2::new(0.0, 30.0), text, pal.text2());

        let mut right = inner.right();
        let mut button = |label: &str, fill: Color32, ink: Color32| {
            let width = ui::text_width(ui, label, theme::FONT_MD).min(200.0) + 32.0;
            let area = Rect::from_min_max(Pos2::new(right - width, inner.bottom() - 32.0), Pos2::new(right, inner.bottom()));
            right = area.left() - 8.0;
            let response = ui.interact(area, ui.id().with(("answer", label)), Sense::click());
            painter.rect_filled(area, 8.0, if response.hovered() { fill.gamma_multiply(0.85) } else { fill });
            painter.text(area.center(), Align2::CENTER_CENTER, label, ui::font(theme::FONT_MD), ink);
            response.clicked()
        };
        let yes = button(&name, pal.red, pal.on(pal.red));
        let no = button("Cancel", pal.fg_a(0.12), pal.text());
        if no {
            self.question = None;
        } else if yes {
            if let Some(action) = self.question.take() {
                let ctx = ui.ctx().clone();
                self.run(&ctx, action.run);
            }
        }
    }
}

/// Keys and what they do, from `x` on. Moves `x` past itself; returns whether it was clicked.
fn hint_button(ui: &Ui, x: &mut f32, bar: Rect, keys: &[String], name: &str, main: bool, pal: &Palette) -> bool {
    const MOST: f32 = 240.0;
    // Key caps are laid out from the right, so their width is needed first.
    let caps = ui::keycaps_width(ui, keys);
    let width = 6.0 + caps + 8.0 + ui::text_width(ui, name, theme::FONT_MD).min(MOST) + 8.0;
    let area = Rect::from_min_size(Pos2::new(*x, bar.center().y - 14.0), Vec2::new(width, 28.0));
    let response = ui.interact(area, ui.id().with(("hint", main)), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(area, 8.0, pal.fg_a(0.07));
    }
    ui::keycaps(ui, ui.painter(), Pos2::new(area.left() + 6.0 + caps, area.center().y), keys, pal, main);
    ui::text_left(ui, ui.painter(), Pos2::new(area.left() + 14.0 + caps, area.center().y), name, theme::FONT_MD, if main { pal.text() } else { pal.text2() }, MOST);
    *x = area.right() + 8.0;
    response.clicked()
}

fn draw_row(ui: &Ui, area: Rect, row: &Row, keys: Option<Combo>, pal: &Palette, icons: &mut crate::apps::IconFinder) {
    let y = area.center().y;
    let icon = Rect::from_center_size(Pos2::new(area.left() + theme::ROW_PAD + ICON / 2.0, y), Vec2::splat(ICON));
    let color = if let What::Copied(e) = &row.what { parse_color(&e.content.text) } else { None };
    match color {
        Some([r, g, b]) => drop(ui.painter().rect_filled(icon, 6.0, Color32::from_rgb(r, g, b))),
        None => ui::icon(ui, ui.painter(), icon, &row.icon, pal, icons),
    }
    let right = area.right() - theme::ROW_PAD;
    // Its own keys say more than what kind of thing it is.
    let label = match keys {
        Some(keys) => ui::keycaps(ui, ui.painter(), Pos2::new(right, y), &keys.labels(), pal, false),
        None => ui::text_right(ui, ui.painter(), Pos2::new(right, y), &row.label, theme::FONT_SM, pal.text3(), 160.0),
    };
    let left = icon.right() + 12.0;
    let room = right - label - 16.0 - left;
    let share = if row.detail.is_empty() { 1.0 } else { 0.65 };
    let name = ui::text_left(ui, ui.painter(), Pos2::new(left, y), &row.name, theme::FONT_MD, pal.text(), room * share);
    ui::text_left(ui, ui.painter(), Pos2::new(left + name + 10.0, y), &row.detail, theme::FONT_SM, pal.text3(), room - name - 10.0);
}

/// "12 km in miles =" small, then the result in the size of a heading.
fn draw_sum(ui: &Ui, area: Rect, sum: &Sum, pal: &Palette) {
    let y = area.center().y;
    let left = area.left() + theme::ROW_PAD;
    let asked = ui::text_left(ui, ui.painter(), Pos2::new(left, y), &format!("{} =", sum.expression), theme::FONT_MD, pal.text2(), area.width() * 0.45);
    let start = left + asked + 10.0;
    let kind = ui::text_right(ui, ui.painter(), Pos2::new(area.right() - theme::ROW_PAD, y), sum.kind, theme::FONT_SM, pal.text3(), 120.0);
    let result = ui::galley(ui, &sum.answer, ui::medium(theme::FONT_XL), pal.text(), area.right() - kind - 24.0 - start);
    ui.painter().galley(Pos2::new(start, y - result.size().y / 2.0), result, pal.text());
}
