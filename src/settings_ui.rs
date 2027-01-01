//! The settings window.

mod shortcuts;
mod windows;

use crate::arrange::Support;
use crate::platform::glass::Glass;
use crate::settings::{Corners, Density, ScreenChoice, Settings, Spot, ThemeChoice};
use crate::theme::{self, Palette};
use crate::{ai, clipboard, daemon, items, platform, screens::{self, Screen}, secrets, store, ui, usage::Usage};
use eframe::egui::{self, Align2, Color32, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};

pub const SETTINGS_W: f32 = 840.0;
pub const SETTINGS_H: f32 = 600.0;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    General,
    Shortcuts,
    Windows,
    Appearance,
    Features,
    Ai,
    Advanced,
    About,
}

const TABS: [(Tab, &str, &str); 8] = [
    (Tab::General, "sliders-horizontal", "General"),
    (Tab::Shortcuts, "keyboard", "Shortcuts"),
    (Tab::Windows, "layout-grid", "Windows"),
    (Tab::Appearance, "palette", "Appearance"),
    (Tab::Features, "blocks", "Features"),
    (Tab::Ai, "message-square", "AI"),
    (Tab::Advanced, "wrench", "Advanced"),
    (Tab::About, "info", "About"),
];

/// Days the clipboard list can keep things.
const KEEP: [(u32, &str); 5] = [(1, "1 day"), (7, "1 week"), (30, "1 month"), (90, "3 months"), (365, "1 year")];

/// Open the window, at the shortcut of an item if one is given.
pub fn run(screenshot: Option<PathBuf>, shortcut_for: Option<String>) -> Result<(), String> {
    let mut vb = egui::ViewportBuilder::default()
        .with_title(format!("{} Settings", crate::APP_NAME))
        .with_app_id(format!("{}-settings", crate::APP_ID))
        .with_inner_size([SETTINGS_W, SETTINGS_H])
        .with_min_inner_size([720.0, 480.0])
        .with_transparent(screenshot.is_none())
        // macOS only: the page reaches up behind the window buttons, like in other Mac apps.
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        .with_icon(Arc::new(crate::logo::icon_data(64)));
    if screenshot.is_some() {
        vb = vb.with_active(false);
    }
    eframe::run_native(
        "forgebar-settings",
        ui::native_options(vb, true),
        Box::new(move |cc| Ok(Box::new(SettingsApp::new(cc, screenshot, shortcut_for)) as Box<dyn eframe::App>)),
    )
    .map_err(|e| e.to_string())
}

/// The connected screens drawn to scale, each with a small launcher where it would open.
/// Clicking one picks it.
fn screen_map(ui: &mut egui::Ui, screens: &[Screen], choice: &mut ScreenChoice, spot: Spot, dragged_to: Option<[f32; 2]>, pal: &Palette) {
    let Some(all) = screens.iter().map(|s| s.rect).reduce(|a, b| a.union(b)) else { return };
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 160.0), Sense::hover());
    let k = (area.width() / all.width()).min((area.height() - 8.0) / all.height());
    let origin = area.center() - all.size() * k / 2.0;
    let to_map = |p: Pos2| origin + (p - all.min) * k;
    for s in screens {
        let r = Rect::from_min_max(to_map(s.rect.min), to_map(s.rect.max)).shrink(2.0);
        let resp = ui.interact(r, ui.id().with(("screen", &s.id)), Sense::click());
        let picked = match choice {
            ScreenChoice::InUse => false,
            ScreenChoice::Main => s.main,
            ScreenChoice::Named(id) => *id == s.id,
        };
        let title = format!("{}, {} \u{d7} {}", s.label, s.rect.width(), s.rect.height());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, picked, &title));
        let line = if picked { Stroke::new(1.5_f32, pal.accent) } else { Stroke::new(1.0_f32, pal.fg_a(0.16)) };
        ui.painter().rect(r, 6.0, pal.fg_a(if resp.hovered() { 0.10 } else { 0.05 }), line, egui::StrokeKind::Inside);
        // In "in use" mode any screen can be the one, so each shows the launcher.
        if picked || *choice == ScreenChoice::InUse {
            let at = screens::place(s.rect, s.unit, spot, dragged_to);
            let size = Vec2::new(theme::WINDOW_W, theme::WINDOW_H) * s.unit * k;
            ui.painter().rect_filled(Rect::from_min_size(to_map(at), size), 2.0, if picked { pal.accent } else { pal.fg_a(0.28) });
        }
        ui.painter().with_clip_rect(r.shrink(4.0)).text(r.center_bottom() - Vec2::new(0.0, 6.0), Align2::CENTER_BOTTOM, &s.label, ui::font(11.0), pal.text2());
        ui::focus_ring(ui, &resp, r, 6.0, pal);
        if resp.on_hover_text(title).clicked() {
            *choice = ScreenChoice::Named(s.id.clone());
        }
    }
}

/// What a keychain request on a background thread came back with.
enum KeyEvent {
    Stored(Result<(), String>, String),
    Removed(Result<(), String>),
}

struct SettingsApp {
    pal: Palette,
    glass: Glass,
    s: Settings,
    screens: Vec<Screen>,
    /// What this desktop lets us do with windows.
    support: Support,
    /// What the system lets people allow us. Empty where there is no such thing.
    permissions: Vec<platform::Permission>,
    had_focus: bool,
    tab: Tab,
    status: String,
    keys: shortcuts::KeyState,
    /// Items another ForgeBar process asks to set a shortcut for.
    wanted: mpsc::Receiver<String>,
    autostart: bool,
    new_root: String,
    key_input: String,
    show_key: bool,
    key_events: (mpsc::Sender<KeyEvent>, mpsc::Receiver<KeyEvent>),
    key_busy: bool,
    shot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
}

impl SettingsApp {
    fn new(cc: &eframe::CreationContext<'_>, shot: Option<PathBuf>, shortcut_for: Option<String>) -> SettingsApp {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        ui::setup_fonts(&cc.egui_ctx);
        let s = Settings::load();
        let glass = Glass::new(cc, shot.is_none(), s.is_dark(), None);
        // Checks only: open a screenshot run on a given page.
        let wanted = std::env::var("FORGEBAR_SHOT_TAB").ok().filter(|_| shot.is_some());
        let tab = TABS.iter().find(|(_, _, n)| Some(*n) == wanted.as_deref()).map(|(t, _, _)| *t).unwrap_or(Tab::General);
        let (ask, wanted) = mpsc::channel::<String>();
        let mut app = SettingsApp {
            pal: Palette::for_settings(&s, glass.active),
            glass,
            screens: platform::screens(),
            support: platform::arranging(),
            permissions: platform::permissions(),
            had_focus: false,
            tab,
            status: String::new(),
            keys: shortcuts::KeyState::new(&cc.egui_ctx, &s, shot.is_some()),
            wanted,
            autostart: platform::launch_at_login_enabled(),
            new_root: String::new(),
            key_input: String::new(),
            show_key: false,
            key_events: mpsc::channel(),
            key_busy: false,
            shot,
            frames: 0,
            shot_requested: false,
            s,
        };
        app.restyle(&cc.egui_ctx);
        if let Some(item) = shortcut_for {
            let _ = ask.send(item);
        }
        #[cfg(target_os = "macos")]
        if app.shot.is_none() {
            let ctx = cc.egui_ctx.clone();
            let _ = crate::ipc::listen(&crate::ipc::settings_socket(), move |cmd, item| {
                if cmd == "close" {
                    // Every change is already saved.
                    std::process::exit(0);
                }
                if !item.is_empty() {
                    let _ = ask.send(item.into());
                    ctx.request_repaint();
                }
                platform::bring_to_front();
                "ok".into()
            });
        }
        app
    }

    fn restyle(&mut self, ctx: &egui::Context) {
        self.pal = Palette::for_settings(&self.s, self.glass.active);
        if self.shot.is_some() {
            self.pal.alpha = 1.0;
        }
        ui::setup_style(ctx, &self.pal);
    }

    fn save(&mut self) {
        // Merge into the file so values written by the launcher (window spot, pins) survive.
        let mine = self.s.clone();
        self.s = Settings::update(move |cur| {
            let keep_drag = cur.dragged_to;
            let keep_pins = cur.pinned_emoji.clone();
            *cur = mine;
            cur.dragged_to = keep_drag;
            cur.pinned_emoji = keep_pins;
        });
        daemon::reload();
    }

    /// A titled group of rows on one quiet surface.
    fn group(&self, ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
        ui.add_space(16.0);
        if !title.is_empty() {
            ui.label(RichText::new(title).font(ui::medium(theme::FONT_MD)).color(self.pal.text2()));
        }
        egui::Frame::default()
            .fill(self.pal.surface())
            .stroke(Stroke::new(1.0_f32, self.pal.separator()))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(16, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.data_mut(|d| d.remove::<bool>(egui::Id::new("has-row")));
                add(ui);
            });
    }

    /// Label and help on the left, the control at the right edge.
    fn row(&self, ui: &mut egui::Ui, label: &str, help: &str, control_w: f32, add: impl FnOnce(&mut egui::Ui)) {
        let pal = self.pal;
        // A hairline between rows, never above the first.
        let has_row = egui::Id::new("has-row");
        let top = ui.cursor().top();
        if ui.data(|d| d.get_temp::<bool>(has_row)).is_some() {
            let r = ui.max_rect();
            ui::hline(ui.painter(), r.left(), r.right(), top, pal.separator());
        }
        ui.data_mut(|d| d.insert_temp(has_row, true));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            let w = (ui.available_width() - control_w - 16.0).max(120.0);
            ui.allocate_ui_with_layout(Vec2::new(w, 28.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(w);
                if help.is_empty() {
                    ui.add_space(5.0);
                }
                ui.label(RichText::new(label).color(pal.text()));
                if !help.is_empty() {
                    ui.add_space(2.0);
                    ui.add(egui::Label::new(RichText::new(help).size(12.0).color(pal.text3())).wrap());
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
        });
        ui.add_space(10.0);
    }

    fn note(&self, ui: &mut egui::Ui, text: &str) {
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(self.pal.text3())).wrap());
    }

    fn general(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let mut at_login = self.autostart;
        let mut changed_login = false;
        self.group(ui, "Startup", |ui| {
            self.row(ui, "Launch at login", "Starts the helper when you sign in, so shortcuts and the clipboard always work", 40.0, |ui| {
                changed_login = ui::toggle(ui, &mut at_login, "Launch at login", &pal);
            });
        });
        if changed_login {
            match platform::set_launch_at_login(at_login) {
                Ok(()) => {
                    self.autostart = at_login;
                    self.s.launch_at_login = at_login;
                    self.s.autostart_written = true;
                    self.save();
                }
                Err(e) => self.status = format!("Could not change startup: {e}"),
            }
        }

        if !self.permissions.is_empty() {
            self.group(ui, "Permissions", |ui| {
                for p in &self.permissions {
                    self.row(ui, p.name, p.help, 120.0, |ui| {
                        if p.given {
                            ui.label(RichText::new("Allowed").color(pal.text2()));
                        } else if ui.button("Allow").on_hover_text("Opens System Settings").clicked() {
                            (p.ask)();
                        }
                    });
                }
            });
        }

        self.placement(ui);

        let mut compact = self.s.compact_mode;
        let mut add_menu = false;
        self.group(ui, "Window", |ui| {
            self.row(ui, "Compact mode", "Show only the search field until you start typing", 40.0, |ui| {
                ui::toggle(ui, &mut compact, "Compact mode", &pal);
            });
            if !cfg!(target_os = "macos") {
                self.row(ui, "App menu entry", "Adds ForgeBar to your system's app list", 140.0, |ui| {
                    add_menu = ui.button("Add to app menu").clicked();
                });
            }
        });
        if compact != self.s.compact_mode {
            self.s.compact_mode = compact;
            self.save();
        }
        if add_menu {
            self.status = match platform::install_menu_entry() {
                Ok(p) => format!("Added to the app menu ({})", crate::files::display_path(&p)),
                Err(e) => format!("Could not add the menu entry: {e}"),
            };
        }
    }

    /// Where the launcher opens: which screen, and where on it.
    fn placement(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let (mut choice, mut spot) = (self.s.screen.clone(), self.s.spot);
        let missing = match &choice {
            ScreenChoice::Named(id) => !self.screens.iter().any(|s| s.id == *id),
            _ => false,
        };
        let help = match (&choice, missing) {
            (_, true) => "The screen you picked is not connected, so the one in use is taken for now",
            (ScreenChoice::InUse, _) => "Opens on the screen you are working on",
            (ScreenChoice::Main, _) => "Opens on your system's main screen",
            (ScreenChoice::Named(_), _) => "Always opens on the screen marked below",
        };
        self.group(ui, "Opens at", |ui| {
            if self.screens.len() > 1 || missing {
                self.row(ui, "Screen", help, 300.0, |ui| {
                    let mut kind = match choice {
                        ScreenChoice::InUse => 0,
                        ScreenChoice::Main => 1,
                        ScreenChoice::Named(_) => 2,
                    };
                    if ui::segmented(ui, &mut kind, &[(0, "In use"), (1, "Main"), (2, "Pick one")], &pal) {
                        choice = match kind {
                            0 => ScreenChoice::InUse,
                            1 => ScreenChoice::Main,
                            _ => screens::pick(&self.screens, &ScreenChoice::Main, |_| None).map_or(ScreenChoice::Main, |s| ScreenChoice::Named(s.id)),
                        };
                    }
                });
                screen_map(ui, &self.screens, &mut choice, spot, self.s.dragged_to, &pal);
            }
            self.row(ui, "Position", if spot == Spot::Dragged { "Drag the launcher by its search field; it opens there next time" } else { "" }, 390.0, |ui| {
                ui::segmented(ui, &mut spot, &[(Spot::Top, "Top"), (Spot::Upper, "Above center"), (Spot::Center, "Center"), (Spot::Dragged, "Where I drag it")], &pal);
            });
        });
        if choice != self.s.screen || spot != self.s.spot {
            (self.s.screen, self.s.spot) = (choice, spot);
            self.save();
            self.s.dragged_to = Settings::load().dragged_to;
        }
    }

    fn appearance(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let mut theme_choice = self.s.theme;
        let mut look = self.s.look.clone();
        ui.add_space(16.0);
        let width = ui.available_width();
        let (r, _) = ui.allocate_exact_size(Vec2::new(width, 4.0 * pal.row_h + 56.0), Sense::hover());
        preview(ui, r, &pal);

        self.group(ui, "Color", |ui| {
            self.row(ui, "Theme", "", 260.0, |ui| {
                ui::segmented(ui, &mut theme_choice, &[(ThemeChoice::Dark, "Dark"), (ThemeChoice::Light, "Light"), (ThemeChoice::System, "Follow system")], &pal);
            });
            self.row(ui, "Accent", "Marks the Enter key, the text cursor and switches", 260.0, |ui| {
                let mut rgb = [pal.accent.r(), pal.accent.g(), pal.accent.b()];
                ui.spacing_mut().interact_size = Vec2::new(28.0, 20.0);
                let custom = look.accent.starts_with('#');
                if ui.color_edit_button_srgb(&mut rgb).on_hover_text("Your own color").changed() {
                    look.accent = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                }
                for (name, on_dark, on_light) in theme::ACCENTS.iter().rev() {
                    let v = if pal.dark { on_dark } else { on_light };
                    let c = Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, *v as u8);
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                    let resp = resp.on_hover_text(*name);
                    let picked = !custom && look.accent == *name;
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, picked, *name));
                    ui.painter().circle_filled(r.center(), if picked { 6.0 } else { 8.0 }, c);
                    if picked {
                        ui.painter().circle_stroke(r.center(), 9.0, Stroke::new(1.5_f32, c));
                    }
                    ui::focus_ring(ui, &resp, r, 10.0, &pal);
                    if resp.clicked() {
                        look.accent = name.to_string();
                    }
                }
            });
            self.row(ui, "Colored icons", "Tint tool icons by type instead of keeping them neutral", 40.0, |ui| {
                ui::toggle(ui, &mut look.colored_icons, "Colored icons", &pal);
            });
        });

        let glass_help = if self.glass.active || self.shot.is_some() {
            "Blurs what is behind the window"
        } else {
            "Your desktop does not offer blur to apps, so the window stays nearly solid to keep text readable"
        };
        self.group(ui, "Glass", |ui| {
            self.row(ui, "Glass window", glass_help, 40.0, |ui| {
                ui::toggle(ui, &mut look.glass, "Glass window", &pal);
            });
            self.row(ui, "Transparency", "", 260.0, |ui| {
                let mut clear = ((1.0 - look.opacity) * 100.0).round();
                ui.spacing_mut().slider_width = 180.0;
                ui.visuals_mut().selection.bg_fill = pal.accent;
                if ui.add_enabled(look.glass, egui::Slider::new(&mut clear, 0.0..=(100.0 - theme::MIN_OPACITY * 100.0).round()).step_by(5.0).suffix("%")).changed() {
                    look.opacity = 1.0 - clear / 100.0;
                }
            });
        });

        self.group(ui, "Shape", |ui| {
            self.row(ui, "Corners", "", 260.0, |ui| {
                ui::segmented(ui, &mut look.corners, &[(Corners::Sharp, "Sharp"), (Corners::Soft, "Soft"), (Corners::Round, "Round")], &pal);
            });
            self.row(ui, "Row height", "", 260.0, |ui| {
                ui::segmented(ui, &mut look.density, &[(Density::Comfortable, "Comfortable"), (Density::Compact, "Compact")], &pal);
            });
        });
        ui.add_space(12.0);
        if ui.button("Restore defaults").clicked() {
            look = Default::default();
        }

        if theme_choice != self.s.theme || look != self.s.look {
            self.s.theme = theme_choice;
            self.s.look = look;
            self.save();
            self.restyle(ui.ctx());
        }
    }

    fn features(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let mut changed = false;
        let mut s = self.s.clone();
        self.group(ui, "Tools", |ui| {
            ui.add_space(12.0);
            self.note(ui, "Hide the tools you do not need, or give one a short alias to type instead of its name");
            ui.add_space(12.0);
            for b in items::TOOLS {
                let mut on = !s.hidden_tools.iter().any(|d| d == b.id);
                let key = b.id.to_string();
                let mut alias = s.aliases.get(&key).cloned().unwrap_or_default();
                let y = ui.cursor().top();
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
                ui::hline(ui.painter(), r.left(), r.right(), y, pal.separator());
                let icon_r = Rect::from_center_size(Pos2::new(r.left() + 10.0, r.center().y), Vec2::splat(20.0));
                ui::tile(ui.painter(), icon_r, b.icon, b.color, &pal);
                ui::text_left(ui, ui.painter(), Pos2::new(icon_r.right() + 12.0, r.center().y), b.name, theme::FONT_MD, if on { pal.text() } else { pal.text3() }, 260.0);
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                    if ui::toggle(ui, &mut on, b.name, &pal) {
                        if on {
                            s.hidden_tools.retain(|d| d != b.id);
                        } else {
                            s.hidden_tools.push(b.id.to_string());
                        }
                        changed = true;
                    }
                    ui.add_space(8.0);
                    if ui.add(ui::field(&mut alias).hint_text("Alias").desired_width(120.0)).changed() {
                        if alias.trim().is_empty() {
                            s.aliases.remove(&key);
                        } else {
                            s.aliases.insert(key, alias);
                        }
                        changed = true;
                    }
                });
            }
        });

        self.group(ui, "Clipboard", |ui| {
            self.row(ui, "Save copied text", "Passwords copied from a password manager are never saved", 40.0, |ui| {
                changed |= ui::toggle(ui, &mut s.clipboard_enabled, "Save copied text", &pal);
            });
            self.row(ui, "Forget after", "Pinned entries stay", 370.0, |ui| {
                changed |= ui::segmented(ui, &mut s.keep_days, &KEEP, &pal);
            });
        });

        let mut remove: Option<usize> = None;
        let mut add = false;
        let mut new_root = std::mem::take(&mut self.new_root);
        self.group(ui, "File search", |ui| {
            self.row(ui, "Include hidden files", "Files and folders whose names start with a dot", 40.0, |ui| {
                changed |= ui::toggle(ui, &mut s.file_search_hidden, "Include hidden files", &pal);
            });
            for (i, r) in s.file_search_roots.iter().enumerate() {
                self.row(ui, r, "", 100.0, |ui| {
                    remove = remove.or(ui.button("Remove").clicked().then_some(i));
                });
            }
            self.row(ui, "Search in this folder", "Your home folder is used when no folder is listed", 320.0, |ui| {
                add = ui.button("Add folder").clicked();
                ui.add(ui::field(&mut new_root).hint_text("~/Projects").desired_width(200.0));
            });
        });
        self.new_root = new_root;
        if let Some(i) = remove {
            s.file_search_roots.remove(i);
            changed = true;
        }
        if add {
            let p = self.new_root.trim().to_string();
            let expanded = if let Some(rest) = p.strip_prefix("~/") { store::home_dir().join(rest).to_string_lossy().to_string() } else { p };
            if !expanded.is_empty() && std::path::Path::new(&expanded).is_dir() {
                s.file_search_roots.push(expanded);
                self.new_root.clear();
                changed = true;
            } else {
                self.status = "That folder does not exist".to_string();
            }
        }
        if changed {
            self.s = s;
            self.save();
        }
    }

    fn poll_key_events(&mut self) {
        while let Ok(ev) = self.key_events.1.try_recv() {
            self.key_busy = false;
            match ev {
                KeyEvent::Stored(Ok(()), _) => {
                    self.s.ai.key_in_keychain = true;
                    self.s.ai.api_key.clear();
                    self.status = "The key is in your system keychain".to_string();
                }
                KeyEvent::Stored(Err(_), key) => {
                    self.s.ai.key_in_keychain = false;
                    self.s.ai.api_key = key;
                    self.status = "No system keychain was available. The key is in your settings file, which only you can read.".to_string();
                }
                KeyEvent::Removed(result) => {
                    self.s.ai.key_in_keychain = false;
                    self.status = match result {
                        Ok(()) => "The key was removed".to_string(),
                        Err(e) => format!("ForgeBar no longer uses the key, but your keychain still holds it: {e}"),
                    };
                }
            }
            self.save();
        }
    }

    fn keychain(&mut self, ctx: &egui::Context, work: impl FnOnce() -> KeyEvent + Send + 'static) {
        self.key_busy = true;
        let (tx, ctx) = (self.key_events.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    fn ai(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        self.note(ui, "Ask AI sends your questions to an OpenAI-compatible service with your own API key. Nothing is sent until you ask something.");
        let mut ai = self.s.ai.clone();
        let saved = secrets::has_key(&ai);
        let busy = self.key_busy;
        let mut input = std::mem::take(&mut self.key_input);
        let mut show = self.show_key;
        let (mut save_key, mut remove_key, mut move_key) = (false, false, false);
        self.group(ui, "Provider", |ui| {
            self.row(ui, "Service address", "https://, or http://localhost for a server on this computer", 320.0, |ui| {
                ui.add(ui::field(&mut ai.base_url).desired_width(300.0));
            });
            self.row(ui, "Model", "", 320.0, |ui| {
                ui.add(ui::field(&mut ai.model).desired_width(300.0));
            });
            let help = match (saved, ai.key_in_keychain) {
                (true, true) => "Saved in your system keychain",
                (true, false) => "Saved in your settings file, which only you can read",
                _ => "Goes into your system keychain",
            };
            self.row(ui, "API key", help, 320.0, |ui| {
                if busy {
                    ui.label(RichText::new("Waiting for your keychain…").color(self.pal.text3()));
                } else if saved {
                    remove_key = ui.button("Remove").clicked();
                    if !ai.key_in_keychain {
                        move_key = ui.button("Move to keychain").clicked();
                    }
                } else {
                    save_key = ui.add_enabled(!input.trim().is_empty(), egui::Button::new("Save")).clicked();
                    if ui.button(if show { "Hide" } else { "Show" }).clicked() {
                        show = !show;
                    }
                    let r = ui.add(ui::field(&mut input).password(!show).hint_text("sk-…").desired_width(170.0));
                    save_key |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !input.trim().is_empty();
                }
            });
        });
        self.show_key = show;
        self.key_input = input;
        if ai.base_url != self.s.ai.base_url || ai.model != self.s.ai.model {
            self.s.ai = ai;
            self.save();
        }
        let ctx = ui.ctx().clone();
        if save_key || move_key {
            let key = if move_key { self.s.ai.api_key.trim().to_string() } else { std::mem::take(&mut self.key_input).trim().to_string() };
            if secrets::valid(&key) {
                self.show_key = false;
                self.keychain(&ctx, move || KeyEvent::Stored(secrets::store(&key), key));
            } else {
                self.status = "That does not look like an API key".to_string();
            }
        } else if remove_key {
            self.s.ai.api_key.clear();
            self.save();
            if self.s.ai.key_in_keychain {
                self.keychain(&ctx, || KeyEvent::Removed(secrets::remove()));
            } else {
                self.status = "The key was removed".to_string();
            }
        }
    }

    fn advanced(&mut self, ui: &mut egui::Ui) {
        let mut reset_rank = false;
        let mut clear_clip = false;
        let mut clear_chat = false;
        let mut open_data = false;
        self.group(ui, "Data", |ui| {
            self.row(ui, "Usage", "Forget what you opened and how often, so nothing moves up any more", 140.0, |ui| {
                reset_rank = ui.button("Forget").clicked();
            });
            self.row(ui, "Clipboard", "Delete everything it kept, pinned entries too", 140.0, |ui| {
                clear_clip = ui.button("Clear").clicked();
            });
            self.row(ui, "Ask AI", "Delete the questions you asked and the answers", 140.0, |ui| {
                clear_chat = ui.button("Delete chat").clicked();
            });
            self.row(ui, "Data folder", "Where snippets, bookmarks and the clipboard list are kept", 140.0, |ui| {
                open_data = ui.button("Open folder").clicked();
            });
        });
        if reset_rank {
            Usage::forget_all();
            self.status = "Usage was forgotten".to_string();
        }
        if clear_clip {
            clipboard::forget_all();
            self.status = "The clipboard list was cleared".to_string();
        }
        if clear_chat {
            ai::forget();
            self.status = "The chat was deleted".to_string();
        }
        if open_data {
            if let Err(e) = platform::open(&store::data_dir().to_string_lossy()) {
                self.status = e;
            }
        }
        let text = if cfg!(windows) {
            "ForgeBar types Ctrl+V for you".to_string()
        } else if cfg!(target_os = "macos") {
            "Allow ForgeBar under Privacy & Security > Accessibility so Enter can paste into the app you were using".to_string()
        } else {
            let tools: Vec<&str> = ["xdotool", "wtype", "ydotool"].into_iter().filter(|t| platform::which(t).is_some()).collect();
            if tools.is_empty() {
                "No paste helper found. Install xdotool with your package manager so Enter can paste into the app you were using. Until then ForgeBar copies and you press Ctrl+V.".to_string()
            } else {
                format!("Paste helper found: {}", tools.join(", "))
            }
        };
        self.group(ui, "Pasting into other apps", |ui| {
            ui.add_space(10.0);
            ui.add(egui::Label::new(RichText::new(text).color(self.pal.text2())).wrap());
            ui.add_space(10.0);
        });
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
            crate::logo::paint(ui.painter(), r);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new(crate::APP_NAME).font(ui::medium(theme::FONT_XXL)).color(pal.text()));
                ui.label(RichText::new(format!("Version {} by {}", crate::VERSION, crate::PUBLISHER)).color(pal.text2()));
            });
        });
        ui.add_space(16.0);
        ui.add(egui::Label::new(RichText::new("Open, find and calculate from the keyboard").color(pal.text2())).wrap());
        ui.add_space(8.0);
        self.note(ui, "Search matching by nucleo (MPL-2.0). Icons by Lucide (ISC licence). IBM Plex by IBM and Noto Emoji by Google (SIL Open Font License).");
    }
}

/// A small launcher drawn with the current choices, so each one shows at once.
fn preview(ui: &egui::Ui, r: Rect, pal: &Palette) {
    let p = ui.painter().with_clip_rect(r);
    // A soft stand-in for a blurred desktop, so transparency has something to show.
    let [tl, tr, bl, br] = [[47.0, 59.0, 71.0], [140.0, 74.0, 43.0], [85.0, 112.0, 127.0], [58.0, 58.0, 64.0]];
    crate::logo::paint_gradient(&p, r, 12.0, |x, y| {
        let c = [0, 1, 2].map(|i| egui::lerp(egui::lerp(tl[i]..=tr[i], x)..=egui::lerp(bl[i]..=br[i], x), y) as u8);
        Color32::from_rgb(c[0], c[1], c[2])
    });
    let win = Rect::from_center_size(r.center(), Vec2::new((r.width() - 96.0).min(440.0), r.height() - 32.0));
    p.rect(win, pal.radius, pal.glass(), Stroke::new(1.0_f32, pal.fg_a(0.16)), egui::StrokeKind::Inside);
    let line = Rect::from_min_size(win.min, Vec2::new(win.width(), pal.row_h));
    let field = Pos2::new(line.left() + 20.0, line.center().y);
    ui::text_left(ui, &p, Pos2::new(field.x + 6.0, field.y), "Open, find or calculate…", theme::FONT_MD, pal.text3(), 300.0);
    p.line_segment([Pos2::new(field.x, field.y - 8.0), Pos2::new(field.x, field.y + 8.0)], Stroke::new(2.0_f32, pal.accent));
    ui::hline(&p, win.left() + 1.0, win.right() - 1.0, line.bottom(), pal.separator());
    let rows = [("clipboard-list", "orange", "Clipboard"), ("file-search", "blue", "Find a file"), ("text-quote", "red", "Snippets")];
    for (i, (icon, color, title)) in rows.into_iter().enumerate() {
        let row = Rect::from_min_size(Pos2::new(win.left() + 8.0, line.bottom() + 8.0 + pal.row_h * i as f32), Vec2::new(win.width() - 16.0, pal.row_h));
        if i == 0 {
            p.rect_filled(row, pal.row_radius, pal.selection());
            ui::keycap(ui, &p, Pos2::new(row.right() - 8.0, row.center().y), "↵", pal, true);
        }
        let tile = Rect::from_center_size(Pos2::new(row.left() + 18.0, row.center().y), Vec2::splat(20.0));
        ui::tile(&p, tile, icon, color, pal);
        ui::text_left(ui, &p, Pos2::new(tile.right() + 12.0, row.center().y), title, theme::FONT_MD, pal.text(), 240.0);
    }
}

impl eframe::App for SettingsApp {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.keys_exit();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;
        self.poll_key_events();
        self.poll_keys(ctx);
        // Screens may have been plugged in, or something allowed, while another window had focus.
        let focus = ctx.input(|i| i.viewport().focused).unwrap_or(false);
        if focus && !self.had_focus {
            self.screens = platform::screens();
            self.support = platform::arranging();
            self.permissions = platform::permissions();
        }
        self.had_focus = focus;
        while let Ok(item) = self.wanted.try_recv() {
            self.tab = Tab::Shortcuts;
            self.record(&item);
        }
        if cfg!(target_os = "macos") {
            for (key, what) in [(Key::W, egui::ViewportCommand::Close), (Key::M, egui::ViewportCommand::Minimized(true))] {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                    ctx.send_viewport_cmd(what);
                }
            }
        }
        if let Some(path) = &self.shot {
            ui::save_picture(ctx, path, self.frames, &mut self.shot_requested);
        }

        let pal = self.pal;
        let screen = ctx.screen_rect().size() * ctx.pixels_per_point();
        self.glass.resize(screen.x.round() as u32, screen.y.round() as u32, 0);
        // The sidebar shows the glass; the page beside it stays calmer for reading.
        let page = pal.window.gamma_multiply(pal.alpha.max(0.92));
        egui::SidePanel::left("tabs")
            .exact_width(200.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::default().fill(pal.glass()).inner_margin(egui::Margin::same(12)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(4.0 + platform::WINDOW_BUTTONS_H);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    crate::logo::paint(ui.painter(), r);
                    ui.label(RichText::new(crate::APP_NAME).font(ui::medium(14.0)).color(pal.text()));
                });
                ui.add_space(16.0);
                for (tab, icon, name) in TABS {
                    let selected = self.tab == tab;
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name));
                    if selected {
                        ui.painter().rect_filled(r, 8.0, pal.selection());
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 8.0, pal.hover());
                    }
                    let ink = if selected { pal.text() } else { pal.text2() };
                    crate::icons::paint(ui.painter(), Pos2::new(r.left() + 18.0, r.center().y), 16.0, icon, ink);
                    ui.painter().text(Pos2::new(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, name, ui::font(theme::FONT_MD), ink);
                    ui::focus_ring(ui, &resp, r.shrink(2.0), 8.0, &pal);
                    if resp.clicked() {
                        self.tab = tab;
                        self.status.clear();
                        self.keys.undo = None;
                    }
                }
            });

        if !self.status.is_empty() {
            let msg = self.status.clone();
            let mut undo = false;
            egui::TopBottomPanel::bottom("status")
                .show_separator_line(false)
                .frame(egui::Frame::default().fill(page).inner_margin(egui::Margin::symmetric(24, 12)))
                .show(ctx, |ui| {
                    undo = shortcuts::status_line(ui, &msg, self.keys.undo.is_some(), &pal);
                });
            if undo {
                self.undo_shortcuts();
            }
        }

        egui::CentralPanel::default().frame(egui::Frame::default().fill(page)).show(ctx, |ui| {
            let title = TABS.iter().find(|(t, _, _)| *t == self.tab).map(|(_, _, n)| *n).unwrap_or("");
            // The scroll bar sits at the window's edge, the page keeps its margins.
            egui::ScrollArea::vertical().id_salt(title).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::default().inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
                    ui.label(RichText::new(title).font(ui::medium(20.0)).color(pal.text()));
                    match self.tab {
                        Tab::General => self.general(ui),
                        Tab::Shortcuts => self.shortcuts(ui),
                        Tab::Windows => self.windows(ui),
                        Tab::Appearance => self.appearance(ui),
                        Tab::Features => self.features(ui),
                        Tab::Ai => self.ai(ui),
                        Tab::Advanced => self.advanced(ui),
                        Tab::About => self.about(ui),
                    }
                });
            });
        });
    }
}
