//! Other programs' windows on Windows, through the ordinary window functions.

use crate::arrange::{Mover, Support, Tell, Window};
use crate::drags::{self, Eyes, Hand};
use crate::zones::Area;
use eframe::egui::{Pos2, Rect, Vec2};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use winsafe::{co, EnumWindows, GetAsyncKeyState, GetCursorPos, GetSystemMetrics, HwndPlace, DwmAttr, HMONITOR, HWND, POINT, RECT, SIZE};

pub fn arranging() -> Support {
    Support::Full
}

/// Windows needs no permission for this.
pub fn allow_arranging() {}

pub fn window_mover(tell: Tell) -> Result<Box<dyn Mover>, String> {
    Ok(Box::new(Shell { on: Arc::default(), tell }))
}

struct Shell {
    on: Arc<AtomicBool>,
    tell: Tell,
}

fn rect(r: RECT) -> Rect {
    Rect::from_min_max(Pos2::new(r.left as f32, r.top as f32), Pos2::new(r.right as f32, r.bottom as f32))
}

fn id(window: &HWND) -> String {
    (window.ptr() as usize).to_string()
}

/// The frame people see. The real one has invisible edges for resizing.
fn seen_frame(window: &HWND) -> Option<Rect> {
    match window.DwmGetWindowAttribute(co::DWMWA::EXTENDED_FRAME_BOUNDS) {
        Ok(DwmAttr::ExtendedFrameBounds(r)) => Some(rect(r)),
        _ => window.GetWindowRect().ok().map(rect),
    }
}

/// The launcher or the bar, which are never arranged.
fn is_ours(window: &HWND) -> bool {
    let title = window.GetWindowText().unwrap_or_default();
    let ours = title == crate::APP_NAME || title == crate::dropbar::title();
    ours && window.GetClassName().is_ok_and(|class| class == "Window Class")
}

/// The desktop and the taskbar count as windows too.
fn is_shell(window: &HWND) -> bool {
    window.GetClassName().is_ok_and(|class| ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class.as_str()))
}

/// All windows, front to back.
fn all() -> Vec<HWND> {
    let found = RefCell::new(Vec::new());
    let _ = EnumWindows(|window| {
        found.borrow_mut().push(window);
        true
    });
    found.into_inner()
}

/// Whether a person sees it: suspended Store apps stay visible on paper.
fn is_shown(window: &HWND) -> bool {
    let cloaked = matches!(window.DwmGetWindowAttribute(co::DWMWA::CLOAKED), Ok(DwmAttr::Cloaked(c)) if c != co::DWM_CLOAKED::default());
    window.IsWindowVisible() && !window.IsIconic() && !cloaked && window.GetWindowText().is_ok_and(|t| !t.is_empty())
}

fn front() -> Option<Window> {
    let mut window = HWND::GetForegroundWindow()?;
    if is_ours(&window) {
        window = all().into_iter().find(|w| !is_ours(w) && !is_shell(w) && is_shown(w))?;
    }
    if is_shell(&window) {
        return None;
    }
    Some(Window { id: id(&window), frame: seen_frame(&window)? })
}

impl Mover for Shell {
    fn front(&mut self) -> Result<Window, String> {
        front().ok_or_else(|| "No window is in front.".into())
    }

    fn areas(&mut self) -> Vec<Area> {
        let work = |screen: Rect| {
            let middle = screen.center();
            let monitor = HMONITOR::MonitorFromPoint(POINT { x: middle.x as i32, y: middle.y as i32 }, co::MONITOR::DEFAULTTONEAREST);
            monitor.GetMonitorInfo().map_or(screen, |info| rect(info.rcWork))
        };
        super::screens().into_iter().map(|s| Area { work: work(s.rect), id: s.id, screen: s.rect, unit: s.unit }).collect()
    }

    fn put(&mut self, window: &Window, to: Rect) -> Result<(), String> {
        let w = all().into_iter().find(|w| id(w) == window.id).ok_or("The window is gone.")?;
        if w.IsZoomed() {
            w.ShowWindow(co::SW::RESTORE);
        }
        // A screen with another scale changes the size on the way in, so the second time counts.
        for _ in 0..2 {
            let (real, seen) = (w.GetWindowRect().map(rect).map_err(|e| e.to_string())?, seen_frame(&w).ok_or("The window is gone.")?);
            let min = to.min - (seen.min - real.min);
            let mut size = to.size() + (real.size() - seen.size());
            if !w.style().has(co::WS::THICKFRAME) {
                // It has one size only.
                size = real.size();
            }
            let (at, size) = (POINT { x: min.x.round() as i32, y: min.y.round() as i32 }, SIZE { cx: size.x.round() as i32, cy: size.y.round() as i32 });
            w.SetWindowPos(HwndPlace::None, at, size, co::SWP::NOZORDER | co::SWP::NOACTIVATE | co::SWP::NOOWNERZORDER)
                .map_err(|e| if e == co::ERROR::ACCESS_DENIED { "Windows protects this window, because its program runs as administrator.".to_string() } else { e.to_string() })?;
        }
        Ok(())
    }

    fn watch(&mut self, on: bool) {
        self.on.store(false, Ordering::Relaxed);
        if on {
            self.on = Arc::new(AtomicBool::new(true));
            drags::follow(Shell { on: Arc::default(), tell: self.tell.clone() }, self.on.clone(), self.tell.clone());
        }
    }
}

impl Eyes for Shell {
    fn hand(&mut self) -> Option<Hand> {
        // Left-handed people may have the buttons the other way round.
        let button = if GetSystemMetrics(co::SM::SWAPBUTTON) == 0 { co::VK::LBUTTON } else { co::VK::RBUTTON };
        let at = GetCursorPos().ok()?;
        Some(Hand { down: GetAsyncKeyState(button), at: Pos2::ZERO + Vec2::new(at.x as f32, at.y as f32), look: true })
    }

    fn front(&mut self) -> Option<Window> {
        front()
    }
}
