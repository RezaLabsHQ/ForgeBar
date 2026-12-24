//! Which screen the launcher opens on, and where on it.
//!
//! "Desktop units" are what the system uses to lay screens out next to each other:
//! physical pixels on Linux and Windows, points on macOS.

use crate::settings::{ScreenChoice, Settings, Spot};
use crate::{platform, theme};
use eframe::egui::{Pos2, Rect, Vec2};

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Stays the same while the screen is connected; this is what settings store.
    pub id: String,
    pub label: String,
    /// In desktop units.
    pub rect: Rect,
    /// Desktop units per point.
    pub unit: f32,
    pub main: bool,
}

/// Desktop units per point for a window that draws at `ppp`.
pub fn window_unit(ppp: f32) -> f32 {
    if cfg!(target_os = "macos") {
        1.0
    } else {
        ppp
    }
}

/// The screen to open on. A chosen screen that is unplugged falls back to the one in use.
pub fn pick(screens: &[Screen], choice: &ScreenChoice, in_use: impl FnOnce(&[Screen]) -> Option<usize>) -> Option<Screen> {
    let main = || screens.iter().find(|s| s.main).or(screens.first());
    let named = match choice {
        ScreenChoice::Named(id) => screens.iter().find(|s| s.id == *id),
        ScreenChoice::Main => main(),
        ScreenChoice::InUse => None,
    };
    named.or_else(|| in_use(screens).and_then(|i| screens.get(i))).or_else(main).cloned()
}

pub fn for_launcher(s: &Settings) -> Option<Screen> {
    pick(&platform::screens(), &s.screen, platform::screen_in_use)
}

pub fn containing(screens: &[Screen], p: Pos2) -> Option<usize> {
    screens.iter().position(|s| p.x >= s.rect.left() && p.x < s.rect.right() && p.y >= s.rect.top() && p.y < s.rect.bottom())
}

/// The launcher's top left corner in desktop units. It is worked out for the full-height
/// window, so the search bar stays put when compact mode grows, and never leaves the screen.
pub fn place(screen: Rect, unit: f32, spot: Spot, dragged_to: Option<[f32; 2]>) -> Pos2 {
    let free = (screen.size() - Vec2::new(theme::WINDOW_W, theme::WINDOW_H) * unit).max(Vec2::ZERO);
    let share = |y: f32| Vec2::new(free.x / 2.0, free.y * y);
    let offset = match (spot, dragged_to) {
        (Spot::Top, _) => share(0.12),
        (Spot::Center, _) => share(0.5),
        (Spot::Dragged, Some([x, y])) if x.is_finite() && y.is_finite() => (Vec2::new(x, y) * unit).clamp(Vec2::ZERO, free),
        _ => share(0.36),
    };
    (screen.min + offset).round()
}

/// Where a dragged window sits on its screen, in points from that screen's corner.
pub fn offset_on_screen(screens: &[Screen], corner: Pos2, unit: f32) -> Option<[f32; 2]> {
    let middle = corner + Vec2::new(theme::WINDOW_W, theme::SEARCH_H) * unit / 2.0;
    let s = &screens[containing(screens, middle)?];
    let d = (corner - s.rect.min) / unit;
    Some([d.x, d.y])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: &str, x: f32, y: f32, w: f32, h: f32, main: bool) -> Screen {
        Screen { id: id.into(), label: id.into(), rect: Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)), unit: 1.0, main }
    }

    /// An upright screen left of the main one, and one with negative coordinates.
    fn desk() -> Vec<Screen> {
        vec![screen("wide", 1080.0, 480.0, 2560.0, 1440.0, true), screen("tall", 0.0, 0.0, 1080.0, 1920.0, false), screen("up", 1080.0, -1080.0, 1920.0, 1080.0, false)]
    }

    #[test]
    fn opens_centered_on_the_chosen_screen() {
        for s in desk() {
            for (unit, spot) in [(1.0, Spot::Upper), (1.0, Spot::Center), (1.0, Spot::Top), (1.25, Spot::Upper), (1.0, Spot::Dragged)] {
                let size = Vec2::new(theme::WINDOW_W, theme::WINDOW_H) * unit;
                let r = Rect::from_min_size(place(s.rect, unit, spot, None), size);
                assert!(s.rect.contains_rect(r), "{r:?} on {}", s.id);
                assert!((r.center().x - s.rect.center().x).abs() <= 1.0);
                assert!(r.center().y <= s.rect.center().y + 1.0, "never below the middle");
            }
        }
    }

    #[test]
    fn screen_choice_falls_back() {
        let d = desk();
        let id = |c: ScreenChoice, used: Option<usize>| pick(&d, &c, |_| used).unwrap().id;
        assert_eq!(id(ScreenChoice::InUse, Some(1)), "tall");
        assert_eq!(id(ScreenChoice::InUse, None), "wide");
        assert_eq!(id(ScreenChoice::Main, Some(1)), "wide");
        assert_eq!(id(ScreenChoice::Named("up".into()), Some(1)), "up");
        assert_eq!(id(ScreenChoice::Named("unplugged".into()), Some(1)), "tall");
        assert!(pick(&[], &ScreenChoice::Main, |_| None).is_none());
    }

    #[test]
    fn a_dragged_spot_comes_back_and_stays_visible() {
        let d = desk();
        let corner = Pos2::new(1500.0, 900.0);
        let off = offset_on_screen(&d, corner, 1.0).unwrap();
        assert_eq!(place(d[0].rect, 1.0, Spot::Dragged, Some(off)), corner);
        // The same spot on a smaller screen is pulled back inside it.
        let r = Rect::from_min_size(place(d[1].rect, 1.0, Spot::Dragged, Some([5000.0, 5000.0])), Vec2::new(theme::WINDOW_W, theme::WINDOW_H));
        assert!(d[1].rect.contains_rect(r));
        // A screen smaller than the window keeps the search bar on screen.
        let tiny = Rect::from_min_size(Pos2::new(50.0, 60.0), Vec2::new(300.0, 200.0));
        assert_eq!(place(tiny, 1.0, Spot::Dragged, Some([9.0, 9.0])), tiny.min);
    }

    #[test]
    fn listing_screens_never_panics() {
        for s in platform::screens() {
            assert!(!s.id.is_empty() && s.rect.width() > 0.0 && s.unit > 0.0, "{s:?}");
        }
    }
}
