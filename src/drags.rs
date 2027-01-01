//! Notices that a window is being dragged on systems that do not say so: I look at the
//! mouse button and at the window in front, and a window that moves while the button is
//! held is a drag. KDE tells by itself and needs none of this.

use crate::arrange::{Drag, News, Tell, Window};
use eframe::egui::Pos2;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// What the mouse is doing.
#[derive(Clone, Copy, Debug)]
pub struct Hand {
    pub down: bool,
    pub at: Pos2,
    /// Whether to look at the window now. False where asking is slow and no bar would open.
    pub look: bool,
}

/// What can be seen on this system. Runs on a thread of its own.
pub trait Eyes: Send + 'static {
    fn hand(&mut self) -> Option<Hand>;
    fn front(&mut self) -> Option<Window>;
}

/// How often the mouse is looked at while nothing happens: often enough to notice a press,
/// and too rarely to be felt on a battery.
const IDLE: Duration = Duration::from_millis(80);
const BUSY: Duration = Duration::from_millis(20);
/// A window or hand that moved less than this stands still.
const STILL: f32 = 6.0;

enum State {
    Idle,
    /// The button is down, and this is the window in front and where it was.
    Held(Option<(Window, Pos2)>),
    Dragging { from: Window, at: Pos2 },
}

/// Turns looks into what happened.
pub struct Follow(State);

impl Follow {
    pub fn new() -> Follow {
        Follow(State::Idle)
    }

    fn idle(&self) -> bool {
        matches!(self.0, State::Idle)
    }

    /// One look. Returns what is new.
    pub fn step(&mut self, hand: Hand, mut front: impl FnMut() -> Option<Window>) -> Option<Drag> {
        match &mut self.0 {
            State::Idle if hand.down => self.0 = State::Held(None),
            State::Idle => {}
            State::Held(_) if !hand.down => self.0 = State::Idle,
            State::Held(_) if !hand.look => {}
            State::Held(Some((_, was))) if was.distance(hand.at) < STILL => {}
            State::Held(seen) => {
                let now = front()?;
                match seen {
                    // The same window at the same size, somewhere else: that is a drag.
                    Some((from, _)) if from.id == now.id && (from.frame.size() - now.frame.size()).length() < STILL => {
                        if from.frame.min.distance(now.frame.min) >= STILL {
                            self.0 = State::Dragging { from: from.clone(), at: hand.at };
                            return Some(Drag::Moving(hand.at));
                        }
                    }
                    // Pressing a window brings it to the front first, and one that filled the
                    // screen shrinks first, so start again from there.
                    _ => *seen = Some((now, hand.at)),
                }
            }
            State::Dragging { at, .. } if hand.down => {
                if *at != hand.at {
                    *at = hand.at;
                    return Some(Drag::Moving(hand.at));
                }
            }
            State::Dragging { from, .. } => {
                let from = from.clone();
                self.0 = State::Idle;
                // Escape puts a dragged window back.
                let back = front().is_none_or(|now| now.id != from.id || now.frame.min.distance(from.frame.min) < STILL);
                return Some(if back { Drag::Ended } else { Drag::Dropped { window: from, at: hand.at } });
            }
        }
        None
    }
}

/// Look until `on` is switched off.
pub fn follow(mut eyes: impl Eyes, on: Arc<AtomicBool>, tell: Tell) {
    std::thread::spawn(move || {
        let mut follow = Follow::new();
        while on.load(Ordering::Relaxed) {
            if let Some(hand) = eyes.hand() {
                if let Some(drag) = follow.step(hand, || eyes.front()) {
                    tell(News::Drag(drag));
                }
            }
            std::thread::sleep(if follow.idle() { IDLE } else { BUSY });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Rect, Vec2};

    fn window(id: &str, x: f32, y: f32, w: f32) -> Window {
        Window { id: id.into(), frame: Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, 300.0)) }
    }

    /// Goes through looks of (button, pointer, window) and returns what was noticed.
    fn story(looks: &[(bool, f32, Window)]) -> Vec<Drag> {
        let mut follow = Follow::new();
        looks.iter().filter_map(|(down, x, w)| follow.step(Hand { down: *down, at: Pos2::new(*x, 0.0), look: true }, || Some(w.clone()))).collect()
    }

    #[test]
    fn a_window_that_follows_the_mouse_is_dragged_and_dropped() {
        let seen = story(&[
            (false, 0.0, window("other", 0.0, 0.0, 500.0)),
            (true, 0.0, window("other", 0.0, 0.0, 500.0)),
            // The press brought another window to the front.
            (true, 10.0, window("a", 100.0, 0.0, 400.0)),
            (true, 60.0, window("a", 150.0, 0.0, 400.0)),
            (true, 90.0, window("a", 180.0, 0.0, 400.0)),
            (false, 90.0, window("a", 180.0, 0.0, 400.0)),
        ]);
        let at = |x| Pos2::new(x, 0.0);
        assert_eq!(seen, [Drag::Moving(at(60.0)), Drag::Moving(at(90.0)), Drag::Dropped { window: window("a", 100.0, 0.0, 400.0), at: at(90.0) }]);
    }

    #[test]
    fn selecting_text_and_resizing_are_no_drags() {
        let still = window("a", 100.0, 0.0, 400.0);
        assert!(story(&[(true, 0.0, still.clone()), (true, 50.0, still.clone()), (true, 150.0, still.clone()), (false, 150.0, still)]).is_empty());
        let wider = |i: f32| window("a", 100.0 - i, 0.0, 400.0 + i);
        assert!(story(&[(true, 0.0, wider(0.0)), (true, 50.0, wider(50.0)), (true, 90.0, wider(90.0)), (false, 90.0, wider(90.0))]).is_empty());
    }

    #[test]
    fn a_cancelled_drag_places_nothing() {
        let (home, away) = (window("a", 100.0, 0.0, 400.0), window("a", 170.0, 0.0, 400.0));
        let seen = story(&[(true, 0.0, home.clone()), (true, 20.0, home.clone()), (true, 70.0, away), (false, 70.0, home)]);
        assert_eq!(seen.last(), Some(&Drag::Ended));
    }
}
