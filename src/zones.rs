//! Places a window can go on a screen, and the bar of them that shows while one is dragged.
//! Only sums live here: `arrange` decides when to use them and the platform moves windows.

use crate::hotkey::Combo;
use eframe::egui::{Pos2, Rect, Vec2};

/// Starts the key of every place among the items, as in "window:left-half".
pub const ITEM: &str = "window:";

/// What a place asks for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Goal {
    /// A part of the screen: left, top, width and height in twelfths.
    Part([u8; 4]),
    /// Start and length in twelfths along the longer side, so thirds stay usable on an
    /// upright screen.
    Along(u8, u8),
    /// In the middle, as large as it is.
    Center,
    NextScreen,
    /// Where it was before ForgeBar moved it.
    Back,
}

/// One place, with everything the launcher and the settings show about it.
#[derive(PartialEq, Debug)]
pub struct Place {
    pub id: &'static str,
    pub name: &'static str,
    pub goal: Goal,
    /// Other words people look for.
    pub words: &'static [&'static str],
    /// The keys offered in settings. Nothing uses them until the person asks for it.
    keys: &'static str,
}

const fn place(id: &'static str, name: &'static str, goal: Goal, words: &'static [&'static str], keys: &'static str) -> Place {
    Place { id, name, goal, words, keys }
}

pub const PLACES: &[Place] = &[
    place("fill", "Fill the screen", Goal::Part([0, 0, 12, 12]), &["maximize", "full", "whole"], "Ctrl+Alt+Enter"),
    place("left-half", "Left half", Goal::Part([0, 0, 6, 12]), &["split", "side", "snap"], "Ctrl+Alt+Left"),
    place("right-half", "Right half", Goal::Part([6, 0, 6, 12]), &["split", "side", "snap"], "Ctrl+Alt+Right"),
    place("top-half", "Top half", Goal::Part([0, 0, 12, 6]), &["upper", "split", "snap"], "Ctrl+Alt+Up"),
    place("bottom-half", "Bottom half", Goal::Part([0, 6, 12, 6]), &["lower", "split", "snap"], "Ctrl+Alt+Down"),
    place("top-left", "Top left quarter", Goal::Part([0, 0, 6, 6]), &["corner", "snap"], "Ctrl+Alt+U"),
    place("top-right", "Top right quarter", Goal::Part([6, 0, 6, 6]), &["corner", "snap"], "Ctrl+Alt+I"),
    place("bottom-left", "Bottom left quarter", Goal::Part([0, 6, 6, 6]), &["corner", "snap"], "Ctrl+Alt+J"),
    place("bottom-right", "Bottom right quarter", Goal::Part([6, 6, 6, 6]), &["corner", "snap"], "Ctrl+Alt+K"),
    place("first-third", "First third", Goal::Along(0, 4), &["left", "top", "column"], "Ctrl+Alt+D"),
    place("middle-third", "Middle third", Goal::Along(4, 4), &["center", "column"], "Ctrl+Alt+F"),
    place("last-third", "Last third", Goal::Along(8, 4), &["right", "bottom", "column"], "Ctrl+Alt+G"),
    place("first-two-thirds", "First two thirds", Goal::Along(0, 8), &["left", "top", "wide"], "Ctrl+Alt+E"),
    place("last-two-thirds", "Last two thirds", Goal::Along(4, 8), &["right", "bottom", "wide"], "Ctrl+Alt+R"),
    place("center", "Center", Goal::Center, &["middle"], "Ctrl+Alt+C"),
    place("next-screen", "Next screen", Goal::NextScreen, &["monitor", "display", "other", "move"], "Ctrl+Alt+Shift+Right"),
    place("back", "Put it back", Goal::Back, &["restore", "undo", "previous", "size"], "Ctrl+Alt+Backspace"),
];

impl Place {
    /// The place called `id`.
    pub fn find(id: &str) -> Option<&'static Place> {
        PLACES.iter().find(|p| p.id == id)
    }

    /// The place an item key such as "window:left-half" stands for.
    pub fn of_item(key: &str) -> Option<&'static Place> {
        Place::find(key.strip_prefix(ITEM)?)
    }

    /// The key that names this place among everything that can have a shortcut.
    pub fn item(&self) -> String {
        format!("{ITEM}{}", self.id)
    }

    /// The keys settings offer for it. None for letters on Windows: many keyboards there type
    /// characters such as @ and € with Ctrl and Alt.
    pub fn suggested(&self) -> Option<Combo> {
        let combo = Combo::parse(self.keys)?;
        (!cfg!(windows) || combo.key.name().len() > 1).then_some(combo)
    }

    /// Which part of a screen it covers, in shares of 1. None when it depends on the window.
    pub fn part(&self, upright: bool) -> Option<Rect> {
        let [x, y, w, h] = match self.goal {
            Goal::Part(part) => part,
            Goal::Along(start, length) if upright => [0, start, 12, length],
            Goal::Along(start, length) => [start, 0, length, 12],
            Goal::Center | Goal::NextScreen | Goal::Back => return None,
        };
        let share = |n: u8| f32::from(n) / 12.0;
        Some(Rect::from_min_size(Pos2::new(share(x), share(y)), Vec2::new(share(w), share(h))))
    }
}

/// A screen and the room on it that panels, docks and menu bars leave free.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    /// The same as `screens::Screen::id`.
    pub id: String,
    /// In the units the system places windows in.
    pub screen: Rect,
    pub work: Rect,
    /// How many of those make one point.
    pub unit: f32,
}

impl Area {
    /// Whether it is taller than wide.
    pub fn upright(&self) -> bool {
        is_upright(self.work.size())
    }
}

/// Whether something of this size stands upright.
pub fn is_upright(size: Vec2) -> bool {
    size.y > size.x
}

/// The part of `work` a place covers, with `gap` around it and between neighbours. The edges
/// are rounded and not the sizes, so neighbours always touch.
pub fn frame(part: Rect, work: Rect, gap: f32) -> Rect {
    let inner = work.shrink(gap / 2.0);
    let at = |p: Pos2| inner.min + p.to_vec2() * inner.size();
    let r = Rect::from_min_max(at(part.min), at(part.max)).shrink(gap / 2.0);
    Rect::from_min_max(r.min.round(), r.max.round())
}

/// The area a window is on: the one that holds most of it.
pub fn area_of(window: Rect, areas: &[Area]) -> Option<usize> {
    let covered = |a: &Area| {
        let both = a.screen.intersect(window);
        both.width().max(0.0) * both.height().max(0.0)
    };
    let most = (0..areas.len()).max_by(|a, b| covered(&areas[*a]).total_cmp(&covered(&areas[*b])))?;
    (covered(&areas[most]) > 0.0).then_some(most)
}

/// The area under the pointer.
pub fn area_at(p: Pos2, areas: &[Area]) -> Option<usize> {
    areas.iter().position(|a| p.x >= a.screen.left() && p.x < a.screen.right() && p.y >= a.screen.top() && p.y < a.screen.bottom())
}

/// Where a window goes. `gap` is in points. `Goal::Back` is not known here.
pub fn target(goal: &Place, window: Rect, areas: &[Area], gap: f32) -> Result<Rect, &'static str> {
    let here = area_of(window, areas).unwrap_or(0);
    let area = areas.get(here).ok_or("No screen was found.")?;
    if let Some(part) = goal.part(area.upright()) {
        return Ok(frame(part, area.work, gap * area.unit));
    }
    let to = match goal.goal {
        Goal::NextScreen if areas.len() < 2 => return Err("There is only one screen."),
        Goal::NextScreen => &areas[(here + 1) % areas.len()],
        _ => area,
    };
    let size = (window.size() * (to.unit / area.unit)).min(to.work.size());
    let free = to.work.size() - size;
    let share = match goal.goal {
        // The same spot on the other screen: in a corner it stays in that corner.
        Goal::NextScreen => {
            let (from, room) = (window.min - area.work.min, area.work.size() - window.size());
            let share = |from: f32, room: f32| if room > 1.0 { (from / room).clamp(0.0, 1.0) } else { 0.5 };
            Vec2::new(share(from.x, room.x), share(from.y, room.y))
        }
        _ => Vec2::splat(0.5),
    };
    let min = (to.work.min + free * share).round();
    Ok(Rect::from_min_size(min, size.round()))
}

// ---------------------------------------------------------------- the bar

/// The layouts on the bar, most used first: the last ones go when the screen is narrow.
const LAYOUTS: &[&[&str]] = &[
    &["fill"],
    &["left-half", "right-half"],
    &["first-two-thirds", "last-third"],
    &["first-third", "last-two-thirds"],
    &["first-third", "middle-third", "last-third"],
    &["top-left", "top-right", "bottom-left", "bottom-right"],
    &["top-half", "bottom-half"],
];

const CARD_LONG: f32 = 112.0;
const CARD_SHORT: f32 = 66.0;
const CARD_GAP: f32 = 12.0;
const BAR_PAD: f32 = 12.0;
/// Between the top of the free room and the bar.
const BAR_TOP: f32 = 10.0;
/// Between two places of one card.
const ZONE_GAP: f32 = 4.0;

/// What the bar needs to know about a screen, all in points from its top left corner. The
/// helper and the process that draws both work the bar out from this, so they agree on it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Room {
    pub work: Rect,
    pub gap: f32,
}

impl Room {
    /// The room on `area`.
    pub fn of(area: &Area, gap: f32) -> Room {
        let point = |p: Pos2| ((p - area.screen.min) / area.unit).to_pos2();
        Room { work: Rect::from_min_max(point(area.work.min), point(area.work.max)), gap }
    }

    /// Where a window would end up in this room.
    pub fn footprint(&self, place: &Place) -> Option<Rect> {
        Some(frame(place.part(is_upright(self.work.size()))?, self.work, self.gap))
    }
}

/// A picture of the screen with places to drop a window on.
pub struct Card {
    pub rect: Rect,
    pub zones: Vec<(&'static Place, Rect)>,
}

/// A place on one of the bar's cards. The same place can be on several.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub card: usize,
    pub place: &'static Place,
}

/// The bar at the top of the screen, in points from the screen's corner.
pub struct Bar {
    pub rect: Rect,
    pub cards: Vec<Card>,
}

impl Bar {
    /// The bar for a screen with this room.
    pub fn new(room: &Room) -> Bar {
        let upright = is_upright(room.work.size());
        let card = if upright { Vec2::new(CARD_SHORT, CARD_LONG) } else { Vec2::new(CARD_LONG, CARD_SHORT) };
        let width = |n: usize| n as f32 * (card.x + CARD_GAP) - CARD_GAP + 2.0 * BAR_PAD;
        let fits = (1..=LAYOUTS.len()).rev().find(|n| width(*n) <= room.work.width() - 2.0 * BAR_TOP).unwrap_or(1);
        let corner = Pos2::new((room.work.center().x - width(fits) / 2.0).round(), room.work.top() + BAR_TOP);
        let rect = Rect::from_min_size(corner, Vec2::new(width(fits), card.y + 2.0 * BAR_PAD));
        let cards = LAYOUTS[..fits]
            .iter()
            .enumerate()
            .map(|(i, ids)| {
                let rect = Rect::from_min_size(corner + Vec2::new(BAR_PAD + i as f32 * (card.x + CARD_GAP), BAR_PAD), card);
                let zone = |id: &&str| Place::find(id).and_then(|p| Some((p, frame(p.part(upright)?, rect, ZONE_GAP))));
                Card { rect, zones: ids.iter().filter_map(zone).collect() }
            })
            .collect();
        Bar { rect, cards }
    }

    /// The place under the pointer. The gaps belong to the nearest place of their card, so
    /// nothing flickers between two of them.
    pub fn spot_at(&self, p: Pos2) -> Option<Spot> {
        let card = self.cards.iter().position(|c| c.rect.contains(p))?;
        let nearest = self.cards[card].zones.iter().min_by(|a, b| a.1.distance_to_pos(p).total_cmp(&b.1.distance_to_pos(p)));
        nearest.map(|(place, _)| Spot { card, place })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(id: &str, x: f32, y: f32, w: f32, h: f32, panel: f32) -> Area {
        let screen = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
        Area { id: id.into(), screen, work: Rect::from_min_max(screen.min, screen.max - Vec2::new(0.0, panel)), unit: 1.0 }
    }

    /// An upright screen left of a wide one with a panel at the bottom.
    fn desk() -> Vec<Area> {
        vec![area("wide", 1080.0, 0.0, 2560.0, 1440.0, 44.0), area("tall", 0.0, -200.0, 1080.0, 1920.0, 0.0)]
    }

    fn go(id: &str, window: Rect, gap: f32) -> Rect {
        target(Place::find(id).unwrap(), window, &desk(), gap).unwrap()
    }

    fn window(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h))
    }

    #[test]
    fn places_cover_the_free_room_without_holes() {
        let here = window(1200.0, 100.0, 800.0, 600.0);
        assert_eq!(go("fill", here, 0.0), desk()[0].work);
        for layout in LAYOUTS {
            for gap in [0.0, 8.0, 16.0] {
                let frames: Vec<Rect> = layout.iter().map(|id| go(id, here, gap)).collect();
                for (i, r) in frames.iter().enumerate() {
                    assert!(desk()[0].work.shrink(gap - 1.0).contains_rect(*r), "{layout:?} {r:?}");
                    assert!(frames[..i].iter().all(|o| !o.shrink(0.5).intersects(r.shrink(0.5))), "{layout:?} overlap");
                }
                let covered: f32 = frames.iter().map(|r| r.area()).sum();
                let whole = desk()[0].work;
                assert!(gap > 0.0 || (covered - whole.area()).abs() < whole.width(), "{layout:?} leaves a hole");
            }
        }
    }

    #[test]
    fn neighbours_are_one_gap_apart_and_one_gap_from_the_edge() {
        let (left, right) = (go("left-half", window(1200.0, 0.0, 500.0, 500.0), 16.0), go("right-half", window(1200.0, 0.0, 500.0, 500.0), 16.0));
        assert_eq!((right.left() - left.right(), left.left() - 1080.0, left.top()), (16.0, 16.0, 16.0));
    }

    #[test]
    fn thirds_lie_on_top_of_each_other_on_an_upright_screen() {
        let there = window(100.0, 0.0, 500.0, 500.0);
        assert_eq!(go("first-third", there, 0.0), window(0.0, -200.0, 1080.0, 640.0));
        assert_eq!(go("last-two-thirds", there, 0.0), window(0.0, 440.0, 1080.0, 1280.0));
    }

    #[test]
    fn center_keeps_the_size_and_never_leaves_the_screen() {
        let r = go("center", window(1100.0, 30.0, 800.0, 600.0), 8.0);
        assert_eq!(r.size(), Vec2::new(800.0, 600.0));
        assert_eq!(r.center(), desk()[0].work.center());
        let huge = go("center", window(1100.0, 0.0, 9000.0, 9000.0), 0.0);
        assert!(desk()[0].work.contains_rect(huge));
    }

    #[test]
    fn the_next_screen_keeps_the_corner() {
        // Bottom right on the wide screen stays bottom right, and round it goes.
        let r = go("next-screen", Rect::from_min_max(Pos2::new(2840.0, 796.0), desk()[0].work.max), 0.0);
        assert_eq!(r.max, desk()[1].work.max);
        assert_eq!(area_of(go("next-screen", r, 0.0), &desk()), Some(0));
        let one = &desk()[..1];
        assert!(target(Place::find("next-screen").unwrap(), r, one, 0.0).is_err());
        assert!(target(Place::find("fill").unwrap(), r, &[], 0.0).is_err());
    }

    #[test]
    fn a_window_belongs_to_the_screen_with_most_of_it() {
        assert_eq!(area_of(window(900.0, 0.0, 1000.0, 500.0), &desk()), Some(0));
        assert_eq!(area_of(window(500.0, 0.0, 700.0, 500.0), &desk()), Some(1));
        assert_eq!(area_of(window(-9000.0, 0.0, 10.0, 10.0), &desk()), None);
        assert_eq!((area_at(Pos2::new(1080.0, 5.0), &desk()), area_at(Pos2::new(1079.0, 5.0), &desk())), (Some(0), Some(1)));
    }

    #[test]
    fn the_bar_fits_every_screen_and_every_place_on_it_can_be_hit() {
        for size in [(3840.0, 2160.0), (1366.0, 768.0), (800.0, 1280.0), (480.0, 320.0)] {
            let room = Room { work: Rect::from_min_size(Pos2::new(0.0, 30.0), Vec2::new(size.0, size.1)), gap: 8.0 };
            let bar = Bar::new(&room);
            assert!(room.work.contains_rect(bar.rect), "{size:?}");
            for (i, (place, r)) in bar.cards.iter().enumerate().flat_map(|(i, c)| c.zones.iter().map(move |z| (i, z))) {
                assert_eq!(bar.spot_at(r.center()), Some(Spot { card: i, place }), "only the card under the pointer");
                assert!(r.width() >= 18.0 && r.height() >= 18.0, "{} is too small to hit", place.id);
                assert!(room.work.contains_rect(room.footprint(place).unwrap()));
            }
            assert!(bar.spot_at(bar.rect.min).is_none() && bar.spot_at(bar.rect.center_bottom() + Vec2::new(0.0, 50.0)).is_none());
        }
        assert_eq!(Bar::new(&Room { work: window(0.0, 0.0, 1920.0, 1080.0), gap: 0.0 }).cards.len(), LAYOUTS.len());
    }

    #[test]
    fn points_take_the_scale_out() {
        let mut a = area("x", 3840.0, 0.0, 3840.0, 2160.0, 80.0);
        a.unit = 2.0;
        assert_eq!(Room::of(&a, 8.0).work, window(0.0, 0.0, 1920.0, 1040.0));
        // The gap is in points, so it doubles in pixels.
        let r = target(Place::find("fill").unwrap(), a.screen, &[a.clone()], 8.0).unwrap();
        assert_eq!(r, a.work.shrink(16.0));
    }

    #[test]
    fn every_place_has_its_own_id_and_keys() {
        for (i, p) in PLACES.iter().enumerate() {
            let combo = Combo::parse(p.keys).unwrap_or_else(|| panic!("{} has odd keys", p.id));
            assert!(PLACES[..i].iter().all(|o| o.id != p.id && Combo::parse(o.keys) != Some(combo)), "{}", p.id);
            assert_eq!(Place::of_item(&p.item()).map(|f| f.id), Some(p.id));
        }
        assert!(LAYOUTS.iter().flat_map(|l| l.iter()).all(|id| Place::find(id).is_some_and(|p| p.part(false).is_some())));
    }
}
