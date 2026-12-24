//! The one icon set of the app: Lucide line icons (ISC licence, see assets/icons),
//! drawn at the exact pixel size and tinted with the text colour around them.

use eframe::egui::{self, Color32, Painter, Pos2, Rect, TextureHandle, Vec2};
use std::collections::HashMap;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn svg(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(include_bytes!(concat!("../assets/icons/", $name, ".svg"))),)*
                _ => None,
            }
        }
        #[cfg(test)]
        const ALL: &[&str] = &[$($name),*];
    };
}

icons!(
    "accessibility",
    "app-window",
    "battery-charging",
    "bell",
    "blocks",
    "bluetooth",
    "book-open",
    "bookmark",
    "calculator",
    "clipboard-list",
    "clock",
    "copy",
    "crosshair",
    "download",
    "file",
    "file-search",
    "folder",
    "gamepad-2",
    "globe",
    "hard-drive",
    "info",
    "keyboard",
    "languages",
    "layers",
    "layout-grid",
    "link",
    "log-out",
    "message-square",
    "monitor",
    "moon",
    "mouse",
    "network",
    "palette",
    "pen",
    "pipette",
    "power",
    "printer",
    "rotate-cw",
    "search",
    "server",
    "settings",
    "share-2",
    "shield",
    "sliders-horizontal",
    "smile",
    "snowflake",
    "square-pen",
    "text-quote",
    "triangle-alert",
    "type",
    "user",
    "volume-2",
    "wifi",
    "wrench",
);

#[cfg(test)]
pub fn exists(name: &str) -> bool {
    svg(name).is_some()
}

type Cache = HashMap<(String, u32), Option<TextureHandle>>;

/// Draw `name` centred at `center`, `size` points wide.
pub fn paint(painter: &Painter, center: Pos2, size: f32, name: &str, color: Color32) {
    let ctx = painter.ctx();
    let px = (size * ctx.pixels_per_point()).round().max(1.0) as u32;
    let key = (name.to_string(), px);
    let id = egui::Id::new("forgebar-icons");
    let cached = ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).get(&key).cloned());
    let texture = cached.unwrap_or_else(|| {
        let image = svg(name).and_then(|bytes| egui_extras::image::load_svg_bytes_with_size(bytes, Some(egui::load::SizeHint::Size(px, px))).ok());
        let texture = image.map(|img| ctx.load_texture(format!("lucide:{name}:{px}"), img, egui::TextureOptions::LINEAR));
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).insert(key, texture.clone()));
        texture
    });
    if let Some(t) = texture {
        let rect = Rect::from_center_size(center, Vec2::splat(size));
        painter.image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws() {
        for name in ALL {
            let img = egui_extras::image::load_svg_bytes_with_size(svg(name).unwrap(), Some(egui::load::SizeHint::Size(32, 32))).unwrap();
            assert!(img.pixels.iter().any(|p| p.a() > 100), "{name} is empty");
        }
    }

    #[test]
    fn every_settings_page_has_an_icon() {
        for (title, _, icon, _) in crate::platform::settings_panels() {
            assert!(svg(icon).is_some(), "{title}: {icon}");
        }
    }
}
