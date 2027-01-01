//! The bar of places that shows at the top of the screen while a window is dragged there,
//! with a preview of where the window would go.
//!
//! It draws in a process of its own (`forgebar --drop-bar`), started when a drag comes near
//! the top: the helper has no window and keeps its small size that way. The mouse goes
//! through it, so the helper decides what is under the pointer and only says what to show.

use crate::screens::{window_unit, Screen};
use crate::theme::{self, Palette};
use crate::zones::{Bar, Card, Place, Room, Spot};
use crate::{platform, settings::Settings, ui};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc;

/// Shows the bar.
pub trait Overlay {
    /// Show the bar on a screen with a place marked, or only get ready to.
    fn show(&mut self, screen: &str, room: &Room, open: bool, spot: Option<Spot>);
    fn close(&mut self);
}

/// One line from the helper: everything to draw from now on.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Line {
    screen: String,
    /// Left, top, right and bottom of the free room, in points.
    work: [f32; 4],
    gap: f32,
    open: bool,
    /// The place marked, and the card it is marked on.
    place: String,
    card: usize,
}

impl Line {
    fn new(screen: &str, room: &Room, open: bool, spot: Option<Spot>) -> Line {
        let w = room.work;
        Line { screen: screen.into(), work: [w.left(), w.top(), w.right(), w.bottom()], gap: room.gap, open, place: spot.map_or("", |s| s.place.id).into(), card: spot.map_or(0, |s| s.card) }
    }

    fn room(&self) -> Room {
        let [left, top, right, bottom] = self.work;
        Room { work: Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom)), gap: self.gap }
    }
}

/// The title of the bar's window, by which it is left out when windows are arranged.
pub fn title() -> String {
    format!("{} places", crate::APP_NAME)
}

/// The helper's end of the process that draws.
#[derive(Default)]
pub struct Process {
    running: Option<(Child, ChildStdin)>,
    last: Option<Line>,
}

impl Process {
    fn start() -> Option<(Child, ChildStdin)> {
        let mut child = platform::quiet_command(&platform::self_exe()).arg("--drop-bar").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
        let input = child.stdin.take()?;
        Some((child, input))
    }

    fn send(&mut self, line: &Line) -> bool {
        let Ok(mut text) = serde_json::to_string(line) else { return false };
        text.push('\n');
        self.running.as_mut().is_some_and(|(_, input)| input.write_all(text.as_bytes()).and_then(|()| input.flush()).is_ok())
    }
}

impl Overlay for Process {
    fn show(&mut self, screen: &str, room: &Room, open: bool, spot: Option<Spot>) {
        let line = Line::new(screen, room, open, spot);
        if self.last.as_ref() == Some(&line) {
            return;
        }
        // Its window stays on one screen, so another screen gets another process.
        if self.last.as_ref().is_some_and(|last| last.screen != line.screen) {
            self.close();
        }
        if self.running.is_none() {
            self.running = Process::start();
        }
        if !self.send(&line) {
            self.close();
        }
        self.last = Some(line);
    }

    fn close(&mut self) {
        self.last = None;
        if let Some((mut child, input)) = self.running.take() {
            // The end of its input ends it.
            drop(input);
            std::thread::spawn(move || child.wait());
        }
    }
}

/// Draw what the lines on the standard input say, until they end.
pub fn run() {
    let (send, lines) = mpsc::channel::<Line>();
    let (give, context) = mpsc::channel::<egui::Context>();
    std::thread::spawn(move || {
        let mut ctx: Option<egui::Context> = None;
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(line) = serde_json::from_str(&line) else { continue };
            let _ = send.send(line);
            ctx = ctx.or_else(|| context.try_recv().ok());
            if let Some(ctx) = &ctx {
                ctx.request_repaint();
            }
        }
        // Nothing here needs saving.
        std::process::exit(0);
    });
    let Ok(first) = lines.recv() else { return };
    if let Err(e) = open(first, lines, give, None) {
        eprintln!("the bar failed: {e}");
    }
}

/// Draw the bar into a file, for checks.
pub fn picture(path: PathBuf) -> Result<(), String> {
    let screens = platform::screens();
    let screen = screens.iter().find(|s| s.main).or(screens.first()).ok_or("no screen")?;
    let size = screen.rect.size() / screen.unit;
    let room = Room { work: Rect::from_min_size(Pos2::new(0.0, 0.0), size - Vec2::new(0.0, 44.0)), gap: Settings::load().windows.gap.points() };
    let place = std::env::var("FORGEBAR_SHOT_PLACE").unwrap_or_default();
    let on_card = |(card, c): (usize, &Card)| c.zones.iter().find(|(p, _)| p.id == place).map(|(place, _)| Spot { card, place });
    let first = Line::new(&screen.id, &room, true, Bar::new(&room).cards.iter().enumerate().find_map(on_card));
    open(first, mpsc::channel().1, mpsc::channel().0, Some(path))
}

fn open(first: Line, lines: mpsc::Receiver<Line>, give: mpsc::Sender<egui::Context>, shot: Option<PathBuf>) -> Result<(), String> {
    let window = egui::ViewportBuilder::default()
        .with_title(title())
        .with_app_id(crate::APP_ID)
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(shot.is_none())
        .with_always_on_top()
        .with_taskbar(false)
        .with_active(false)
        .with_mouse_passthrough(true)
        // Keeps X11 window managers from giving it the focus or a place of their own.
        .with_window_type(egui::X11WindowType::Notification);
    let mut native = ui::native_options(window, false);
    let id = first.screen.clone();
    // Screens are read once the window system has started: see the launcher.
    native.window_builder = Some(Box::new(move |window| match platform::screens().into_iter().find(|s| s.id == id) {
        Some(Screen { rect, unit, .. }) => window.with_position((rect.min.to_vec2() / unit).to_pos2()).with_inner_size(rect.size() / unit),
        None => window,
    }));
    let start = move |cc: &eframe::CreationContext<'_>| {
        ui::setup_fonts(&cc.egui_ctx);
        let settings = Settings::load();
        let mut pal = Palette::for_settings(&settings, false);
        pal.alpha = 1.0;
        ui::setup_style(&cc.egui_ctx, &pal);
        #[cfg(target_os = "macos")]
        platform::show_on_every_space();
        let _ = give.send(cc.egui_ctx.clone());
        let unit = platform::screens().into_iter().find(|s| s.id == first.screen).map_or(1.0, |s| s.unit);
        Ok(Box::new(Drawing { pal, unit, now: first, lines, shot, frames: 0, asked: false }) as Box<dyn eframe::App>)
    };
    eframe::run_native(crate::APP_NAME, native, Box::new(start)).map_err(|e| e.to_string())
}

struct Drawing {
    pal: Palette,
    /// The scale of the screen. The window can have another one.
    unit: f32,
    now: Line,
    lines: mpsc::Receiver<Line>,
    shot: Option<PathBuf>,
    frames: u32,
    asked: bool,
}

impl eframe::App for Drawing {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        if self.shot.is_some() {
            [0.35, 0.38, 0.42, 1.0]
        } else {
            [0.0; 4]
        }
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frames += 1;
        if let Some(line) = self.lines.try_iter().last() {
            self.now = line;
        }
        // The mouse is somewhere else, so this also runs when nothing asks for it.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        if self.now.open {
            let unit = self.unit / window_unit(ctx.pixels_per_point());
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("bar")));
            paint(&painter, &self.now, unit, &self.pal);
        }
        if let Some(path) = &self.shot {
            ui::save_picture(ctx, path, self.frames, &mut self.asked);
        }
    }
}

fn paint(painter: &egui::Painter, now: &Line, unit: f32, pal: &Palette) {
    let room = now.room();
    let scaled = |r: Rect| Rect::from_min_max((r.min.to_vec2() * unit).to_pos2(), (r.max.to_vec2() * unit).to_pos2());
    let chosen = Place::find(&now.place);
    if let Some(r) = chosen.and_then(|p| room.footprint(p)).map(scaled) {
        let r = r.shrink(2.0);
        painter.rect(r, 12.0, pal.accent.gamma_multiply(0.22), Stroke::new(2.0_f32, pal.accent), StrokeKind::Inside);
        let name = painter.layout_no_wrap(chosen.map_or("", |p| p.name).into(), ui::medium(theme::FONT_LG), pal.text());
        let label = Rect::from_center_size(r.center(), name.size() + Vec2::new(28.0, 16.0));
        painter.rect(label, 10.0, pal.panel(), Stroke::new(1.0_f32, pal.separator()), StrokeKind::Inside);
        painter.galley(label.center() - name.size() / 2.0, name, pal.text());
    }
    let bar = Bar::new(&room);
    let r = scaled(bar.rect);
    painter.rect_filled(r.translate(Vec2::new(0.0, 3.0)).expand(1.0), 17.0, Color32::from_black_alpha(50));
    painter.rect(r, 16.0, pal.panel(), Stroke::new(1.0_f32, pal.separator()), StrokeKind::Inside);
    for (i, card) in bar.cards.iter().enumerate() {
        for (place, zone) in &card.zones {
            draw_zone(painter, scaled(*zone), i == now.card && place.id == now.place, pal);
        }
    }
}

/// One place on a small picture of the screen. Also used by the settings.
pub fn draw_zone(painter: &egui::Painter, r: Rect, marked: bool, pal: &Palette) {
    let (fill, line) = if marked { (pal.accent, pal.accent) } else { (pal.fg_a(0.14), pal.fg_a(0.34)) };
    painter.rect(r, 5.0, fill, Stroke::new(1.0_f32, line), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_the_same_on_the_other_side() {
        let room = Room { work: Rect::from_min_max(Pos2::new(0.0, 28.5), Pos2::new(1280.0, 720.0)), gap: 8.0 };
        let line = Line::new("DP-1", &room, true, Place::find("left-half").map(|place| Spot { card: 1, place }));
        let there: Line = serde_json::from_str(&serde_json::to_string(&line).unwrap()).unwrap();
        assert_eq!((there.room(), there.place.as_str(), there.card), (room, "left-half", 1));
        assert!(!serde_json::to_string(&line).unwrap().contains('\n'));
    }
}
