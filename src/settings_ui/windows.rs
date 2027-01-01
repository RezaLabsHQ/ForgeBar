//! Settings > Windows: where windows can be put, with which keys, and the bar for dragging.

use super::shortcuts::{item_row, Ask};
use super::SettingsApp;
use crate::arrange::Support;
use crate::items::Icon;
use crate::settings::Gap;
use crate::zones::{Goal, PLACES};
use crate::{platform, ui};
use eframe::egui;

impl SettingsApp {
    pub(super) fn windows(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        if !self.support.note().is_empty() {
            ui.add_space(12.0);
            self.note(ui, self.support.note());
        }
        match self.support {
            Support::Nothing(_) => return,
            Support::NeedsAccess(_) => {
                ui.add_space(8.0);
                if ui.button("Allow in System Settings").clicked() {
                    platform::allow_arranging();
                }
            }
            Support::Full | Support::NoBar(_) => {}
        }

        let mut s = self.s.windows.clone();
        self.group(ui, "Dragging", |ui| {
            let help = if cfg!(windows) {
                "Drag a window to the top and let go on a place. Windows 11 shows its own there, which you can turn off in its Multitasking settings"
            } else {
                "Drag a window to the top and let go on a place. A preview shows where it will go"
            };
            self.row(ui, "Show places at the top of the screen", help, 40.0, |ui| {
                ui.add_enabled_ui(!matches!(self.support, Support::NoBar(_)), |ui| ui::toggle(ui, &mut s.drop_bar, "Show places at the top of the screen", &pal));
            });
            self.row(ui, "Gaps between windows", "", 240.0, |ui| {
                ui::segmented(ui, &mut s.gap, &[(Gap::None, "None"), (Gap::Small, "Small"), (Gap::Large, "Large")], &pal);
            });
        });
        if s != self.s.windows {
            self.s.windows = s;
            self.save();
        }

        let mut asked: Option<(String, Ask)> = None;
        let mut suggest = false;
        let mut icons = self.keys.take_icons();
        self.group(ui, "Places", |ui| {
            let help = "They move the window you work in. You can also type their names in ForgeBar";
            self.row(ui, "Keys for places", help, 170.0, |ui| {
                suggest = ui.button("Use suggested keys").on_hover_text("Only for places that have none yet").clicked();
            });
            for place in PLACES {
                let item = place.item();
                let trouble = self.key_trouble(&item);
                let about = match place.goal {
                    Goal::Back => "Where you had it before",
                    Goal::Center => "As large as it is",
                    Goal::Along(..) => "Side by side, or stacked on an upright screen",
                    _ => "",
                };
                let bad = trouble.is_some() && !self.keys.is_recording(&item);
                item_row(ui, &Icon::Place(place.id), place.name, trouble.unwrap_or(about), bad, &pal, &mut icons, |ui| {
                    // It keeps its room where there is nothing to remove, so the fields line up.
                    let has_keys = self.s.shortcuts.get(&item).is_some();
                    if ui.add_visible(has_keys, egui::Button::new("Remove")).clicked() {
                        asked = Some((item.clone(), Ask::Remove));
                    }
                    asked = self.key_field(ui, &item).map(|ask| (item.clone(), ask)).or(asked.take());
                });
            }
        });
        self.keys.give_icons(icons);
        self.key_setup(ui);
        if suggest {
            self.use_suggested_keys();
        }
        if let Some((item, ask)) = asked {
            self.ask_keys(&item, ask);
        }
    }

    /// Give the suggested keys to every place without any, as far as they are free.
    fn use_suggested_keys(&mut self) {
        let before = self.s.shortcuts.clone();
        let mut added = 0;
        for place in PLACES {
            let item = place.item();
            let Some(combo) = place.suggested().filter(|c| self.s.shortcuts.get(&item).is_none() && self.s.shortcuts.owner(*c).is_none()) else { continue };
            self.s.shortcuts.set(&item, combo);
            added += 1;
        }
        if added == 0 {
            self.status = "Every place with a suggestion has keys already".into();
            self.keys.undo = None;
        } else {
            self.use_shortcuts(before, format!("Added {added} shortcuts"));
        }
    }
}
