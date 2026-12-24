//! Colours and sizes. Surfaces are neutral graphite glass; one accent marks the key
//! that Enter strikes, the text cursor and switches that are on.

use crate::settings::{Corners, Density, Settings};
use eframe::egui::Color32;

pub const WINDOW_W: f32 = 720.0;
pub const WINDOW_H: f32 = 480.0;
/// The search field; in compact mode it is the whole window until something is typed.
pub const SEARCH_H: f32 = 60.0;
pub const BAR_H: f32 = 40.0;
pub const TITLE_H: f32 = 32.0;
pub const EMOJI_H: f32 = 80.0;
pub const LIST_PAD: f32 = 10.0;
pub const ROW_PAD: f32 = 10.0;
pub const FONT_SM: f32 = 12.0;
pub const FONT_MD: f32 = 14.0;
pub const FONT_LG: f32 = 18.0;
pub const FONT_XL: f32 = 20.0;
pub const FONT_XXL: f32 = 26.0;

/// Accent name, on dark, on light. Each reads at 4.5:1 or better on its background.
pub const ACCENTS: [(&str, u32, u32); 6] = [
    ("Ember", 0xFF8F52, 0xB8430B),
    ("Brass", 0xE2B340, 0x7D5A00),
    ("Moss", 0x86C48A, 0x2F7038),
    ("Steel", 0x83B7EA, 0x1F64A8),
    ("Rose", 0xF394A7, 0xB02E51),
    ("Graphite", 0xDEDEDB, 0x3B3B3E),
];

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub window: Color32,
    pub fg: Color32,
    pub accent: Color32,
    pub green: Color32,
    pub blue: Color32,
    pub yellow: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub magenta: Color32,
    pub purple: Color32,
    /// How solid the window is: 1.0 without glass.
    pub alpha: f32,
    pub radius: f32,
    pub row_radius: f32,
    pub row_h: f32,
    pub colored_icons: bool,
}

/// Clearer than this, a bright window behind would drown the text.
pub const MIN_OPACITY: f32 = 0.6;

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn accent(name: &str, dark: bool) -> Color32 {
    if let Some([r, g, b]) = crate::clipboard::parse_color(name) {
        return Color32::from_rgb(r, g, b);
    }
    let (_, on_dark, on_light) = ACCENTS.iter().find(|(n, _, _)| *n == name).unwrap_or(&ACCENTS[0]);
    hex(if dark { *on_dark } else { *on_light })
}

fn luminance(c: Color32) -> f32 {
    let l = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl Palette {
    /// `blurred` says whether the system really blurs what is behind the window.
    pub fn for_settings(s: &Settings, blurred: bool) -> Palette {
        let dark = s.is_dark();
        let look = &s.look;
        let opacity = if look.opacity.is_finite() { look.opacity.clamp(MIN_OPACITY, 1.0) } else { 0.8 };
        let alpha = match (look.glass, blurred) {
            (false, _) => 1.0,
            (true, true) => opacity,
            // Without blur, whatever is behind would fight with the text.
            (true, false) => opacity.max(0.96),
        };
        let radius: f32 = match look.corners {
            Corners::Sharp => 4.0,
            Corners::Soft => 14.0,
            Corners::Round => 20.0,
        };
        let pick = |d: u32, l: u32| hex(if dark { d } else { l });
        Palette {
            dark,
            window: pick(0x18181A, 0xF6F6F5),
            fg: pick(0xF4F4F2, 0x18181A),
            accent: accent(&look.accent, dark),
            green: pick(0x7CC79A, 0x2C6E49),
            blue: pick(0x83B7EA, 0x1F64A8),
            yellow: pick(0xE2B340, 0x7D5A00),
            orange: pick(0xF29A5C, 0xA84E10),
            red: pick(0xEE8079, 0xB3322B),
            magenta: pick(0xE293BE, 0x96306B),
            purple: pick(0xB3A1EC, 0x5B45B0),
            alpha,
            radius,
            // Rows sit LIST_PAD inside the window, so their corners share its centre.
            row_radius: (radius - LIST_PAD).max(4.0),
            row_h: if look.density == Density::Compact { 34.0 } else { 42.0 },
            colored_icons: look.colored_icons,
        }
    }

    /// The window colour with its glass opacity.
    pub fn glass(&self) -> Color32 {
        self.window.gamma_multiply(self.alpha)
    }

    /// The text colour at `pct` strength, mixed the way the eye expects.
    pub fn fg_a(&self, pct: f32) -> Color32 {
        self.fg.gamma_multiply(pct.clamp(0.0, 1.0))
    }

    /// Clearer glass needs stronger secondary text.
    fn lift(&self) -> f32 {
        (1.0 - self.alpha) * 0.5
    }

    pub fn text(&self) -> Color32 {
        self.fg
    }
    pub fn text2(&self) -> Color32 {
        self.fg_a(0.74 + self.lift())
    }
    pub fn text3(&self) -> Color32 {
        self.fg_a(if self.dark { 0.6 } else { 0.68 } + self.lift())
    }
    pub fn separator(&self) -> Color32 {
        self.fg_a(0.09)
    }
    pub fn selection(&self) -> Color32 {
        self.fg_a(0.11)
    }
    pub fn hover(&self) -> Color32 {
        self.fg_a(0.05)
    }
    pub fn surface(&self) -> Color32 {
        self.fg_a(0.045)
    }
    /// Menus and dialogs above the window: solid, because they cover text.
    pub fn panel(&self) -> Color32 {
        hex(if self.dark { 0x242427 } else { 0xFFFFFF })
    }
    /// Text on a filled accent or red area.
    pub fn on(&self, fill: Color32) -> Color32 {
        let ink = hex(0x18181A);
        if contrast(fill, ink) >= contrast(fill, Color32::WHITE) { ink } else { Color32::WHITE }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ThemeChoice;

    fn over(top: Color32, bottom: Color32) -> Color32 {
        let k = 1.0 - top.a() as f32 / 255.0;
        let m = |t: u8, b: u8| (t as f32 + b as f32 * k).round() as u8;
        Color32::from_rgb(m(top.r(), bottom.r()), m(top.g(), bottom.g()), m(top.b(), bottom.b()))
    }

    #[test]
    fn text_and_accents_are_readable() {
        for theme in [ThemeChoice::Dark, ThemeChoice::Light] {
            for (name, _, _) in ACCENTS {
                let mut s = Settings { theme, ..Settings::default() };
                s.look.accent = name.into();
                let p = Palette::for_settings(&s, true);
                let row = over(p.selection(), p.window);
                for (what, c) in [("text2", over(p.text2(), row)), ("text3", over(p.text3(), row))] {
                    assert!(contrast(c, row) >= 4.5, "{theme:?} {what} {}", contrast(c, row));
                }
                assert!(contrast(p.accent, p.window) >= 4.5, "{theme:?} {name}");
                assert!(contrast(p.on(p.accent), p.accent) >= 4.5, "{theme:?} on {name}");
                assert!(contrast(p.on(p.red), p.red) >= 4.5);
            }
        }
    }

    #[test]
    fn glass_stays_readable_without_blur_and_with_bad_values() {
        let mut s = Settings::default();
        s.look.opacity = 0.1;
        assert_eq!(Palette::for_settings(&s, true).alpha, MIN_OPACITY);
        assert!(Palette::for_settings(&s, false).alpha >= 0.95);
        s.look.opacity = f32::NAN;
        assert_eq!(Palette::for_settings(&s, true).alpha, 0.8);
        s.look.glass = false;
        assert_eq!(Palette::for_settings(&s, true).alpha, 1.0);
    }
}
