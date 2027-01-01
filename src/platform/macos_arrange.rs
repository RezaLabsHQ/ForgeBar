//! Other programs' windows on macOS. System Events moves them, which needs the
//! Accessibility permission, the same one that pasting needs.

use super::imp::{applescript, applescript_output};
use crate::arrange::{Mover, Support, Tell, Window};
use crate::drags::{self, Eyes, Hand};
use crate::zones::{self, Area};
use eframe::egui::{Pos2, Rect, Vec2};
use macos_accessibility_client::accessibility::{application_is_trusted, application_is_trusted_with_prompt};
use objc2_app_kit::{NSEvent, NSScreen};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

pub fn arranging() -> Support {
    if application_is_trusted() {
        Support::Full
    } else {
        Support::NeedsAccess("macOS lets ForgeBar move windows once you allow it under Privacy & Security > Accessibility.")
    }
}

/// Have macOS put ForgeBar on its Accessibility list, and open that list.
pub fn allow_arranging() {
    application_is_trusted_with_prompt();
    let _ = super::open("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
}

pub fn window_mover(tell: Tell) -> Result<Box<dyn Mover>, String> {
    Ok(Box::new(SystemEvents { on: Arc::default(), tell }))
}

/// The free room on each screen, with y growing downwards like in `super::screens`. macOS
/// only tells its main thread.
fn areas() -> Vec<Area> {
    let (send, found) = mpsc::channel();
    dispatch2::DispatchQueue::main().exec_async(move || {
        let Some(main_thread) = objc2::MainThreadMarker::new() else { return };
        let screens = super::screens();
        let main_h = screens.iter().find(|s| s.main).map_or(0.0, |s| s.rect.height());
        let frames = NSScreen::screens(main_thread);
        let work = frames.iter().map(|s| {
            let f = s.visibleFrame();
            let corner = Pos2::new(f.origin.x as f32, main_h - (f.origin.y + f.size.height) as f32);
            Rect::from_min_size(corner, Vec2::new(f.size.width as f32, f.size.height as f32))
        });
        let _ = send.send(screens.into_iter().zip(work).map(|(s, work)| Area { id: s.id, screen: s.rect, work, unit: 1.0 }).collect());
    });
    found.recv_timeout(Duration::from_secs(1)).unwrap_or_default()
}

/// The process and the frame of the window in front, one number on each line.
const FRONT: [&str; 11] = [
    "tell application \"System Events\"",
    "set p to first application process whose frontmost is true",
    "set w to value of attribute \"AXFocusedWindow\" of p",
    "set full to false",
    "try",
    "set full to value of attribute \"AXFullScreen\" of w",
    "end try",
    "set {x, y} to position of w",
    "set {a, b} to size of w",
    "return (unix id of p as text) & linefeed & x & linefeed & y & linefeed & a & linefeed & b & linefeed & full",
    "end tell",
];

/// The size can be held back by the screen the window is on, so the position comes first, and
/// once more at the end for windows that grew the other way.
const PUT: [&str; 9] = [
    "tell application \"System Events\"",
    "set p to first application process whose unix id is ((item 1 of argv) as integer)",
    "set w to value of attribute \"AXFocusedWindow\" of p",
    "set spot to {(item 2 of argv) as integer, (item 3 of argv) as integer}",
    "set position of w to spot",
    "set size of w to {(item 4 of argv) as integer, (item 5 of argv) as integer}",
    "delay 0.02",
    "set position of w to spot",
    "end tell",
];

/// What `FRONT` returned.
fn read_front(said: &str) -> Option<(Window, bool)> {
    let mut lines = said.lines().map(str::trim);
    let id = lines.next().filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))?;
    let mut number = || lines.next()?.parse::<f32>().ok();
    let frame = Rect::from_min_size(Pos2::new(number()?, number()?), Vec2::new(number()?, number()?));
    Some((Window { id: id.into(), frame }, lines.next() == Some("true")))
}

struct SystemEvents {
    on: Arc<AtomicBool>,
    tell: Tell,
}

const NOT_ALLOWED: &str = "Allow ForgeBar under Privacy & Security > Accessibility first.";

impl Mover for SystemEvents {
    fn front(&mut self) -> Result<Window, String> {
        if !application_is_trusted() {
            return Err(NOT_ALLOWED.into());
        }
        match applescript_output(&FRONT, &[]).as_deref().and_then(read_front) {
            Some((_, true)) => Err("This window fills the whole screen. Leave full screen first.".into()),
            Some((window, false)) => Ok(window),
            None => Err("No window is in front, or macOS does not let ForgeBar control System Events.".into()),
        }
    }

    fn areas(&mut self) -> Vec<Area> {
        areas()
    }

    fn put(&mut self, window: &Window, to: Rect) -> Result<(), String> {
        let numbers = [to.left(), to.top(), to.width(), to.height()].map(|n| (n as i32).to_string());
        let args: Vec<&str> = [window.id.as_str()].into_iter().chain(numbers.iter().map(String::as_str)).collect();
        if applescript(&PUT, &args) {
            Ok(())
        } else {
            Err("This window cannot be moved.".into())
        }
    }

    fn watch(&mut self, on: bool) {
        self.on.store(false, Ordering::Relaxed);
        if on {
            self.on = Arc::new(AtomicBool::new(true));
            drags::follow(Look { areas: Vec::new(), down: false }, self.on.clone(), self.tell.clone());
        }
    }
}

/// Watches the mouse. Asking for the window takes a tenth of a second, so that only happens
/// near the top of a screen, with the button held.
struct Look {
    areas: Vec<Area>,
    down: bool,
}

/// The upper share of a screen where a drag can matter.
const NEAR_TOP: f32 = 0.35;

impl Eyes for Look {
    fn hand(&mut self) -> Option<Hand> {
        let down = NSEvent::pressedMouseButtons() & 1 == 1;
        if down && !self.down {
            self.areas = if application_is_trusted() { areas() } else { Vec::new() };
        }
        self.down = down;
        let main_h = self.areas.iter().find(|a| a.screen.min == Pos2::ZERO).map_or(0.0, |a| a.screen.height());
        let p = NSEvent::mouseLocation();
        let at = Pos2::new(p.x as f32, main_h - p.y as f32);
        let look = zones::area_at(at, &self.areas).is_some_and(|i| at.y < self.areas[i].screen.top() + self.areas[i].screen.height() * NEAR_TOP);
        Some(Hand { down, at, look })
    }

    fn front(&mut self) -> Option<Window> {
        applescript_output(&FRONT, &[]).as_deref().and_then(read_front).filter(|(_, full)| !full).map(|(window, _)| window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_of_system_events_is_read() {
        let (window, full) = read_front("512\n-1440\n25\n1440\n875\nfalse\n").unwrap();
        assert_eq!((window.id.as_str(), window.frame.min, full), ("512", Pos2::new(-1440.0, 25.0), false));
        assert!(read_front("512\n0\n0\n10\n10\ntrue").unwrap().1);
        for bad in ["", "x\n1\n2\n3\n4\nfalse", "5\n1\n2\n3"] {
            assert!(read_front(bad).is_none(), "{bad:?}");
        }
    }
}
