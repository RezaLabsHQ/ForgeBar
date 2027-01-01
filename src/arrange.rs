//! The helper's side of arranging windows. It puts the window in front where a shortcut or
//! the launcher says, and offers places on a bar while a window is dragged to the top.
//!
//! All of it happens on one thread, so two requests never pull at the same window.

use crate::dropbar::{self, Overlay};
use crate::settings::Settings;
use crate::zones::{self, Area, Bar, Goal, Place, Room, Spot};
use crate::platform;
use eframe::egui::{Pos2, Rect};
use std::collections::VecDeque;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// A window of any program. The id only means something to the platform.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub id: String,
    pub frame: Rect,
}

/// What a dragged window does.
#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    Moving(Pos2),
    /// `window` has the frame it had before the drag.
    Dropped { window: Window, at: Pos2 },
    /// Over without a drop.
    Ended,
}

/// What a platform reports by itself.
pub enum News {
    Drag(Drag),
    /// The window manager started again and forgot what it was asked.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    Restarted,
}

pub type Tell = Arc<dyn Fn(News) + Send + Sync>;

/// What a system can do with the windows of other programs. Errors are sentences for people.
pub trait Mover {
    /// The window being worked in, never the launcher.
    fn front(&mut self) -> Result<Window, String>;
    fn areas(&mut self) -> Vec<Area>;
    fn put(&mut self, window: &Window, to: Rect) -> Result<(), String>;
    /// Report drags from now on, or stop.
    fn watch(&mut self, on: bool);
}

/// How much of this works on the desktop in use. Each system knows only some of these.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub enum Support {
    Full,
    /// Everything but the bar, and why.
    NoBar(&'static str),
    /// Nothing until the person allows it in the system's settings.
    NeedsAccess(&'static str),
    Nothing(&'static str),
}

impl Support {
    /// Whether places can be offered at all.
    pub fn any(&self) -> bool {
        !matches!(self, Support::Nothing(_))
    }

    /// What to know about it, if anything.
    pub fn note(&self) -> &'static str {
        match self {
            Support::Full => "",
            Support::NoBar(why) | Support::NeedsAccess(why) | Support::Nothing(why) => why,
        }
    }
}

enum Ask {
    Place(&'static Place, Duration),
    News(News),
    Settings,
    Stop(mpsc::Sender<()>),
}

/// Takes requests from any thread.
#[derive(Clone)]
pub struct Arranger {
    asks: mpsc::Sender<Ask>,
}

impl Arranger {
    pub fn start() -> Arranger {
        let (asks, todo) = mpsc::channel();
        let theirs = asks.clone();
        let tell: Tell = Arc::new(move |news| drop(theirs.send(Ask::News(news))));
        std::thread::spawn(move || {
            let mut work = match platform::window_mover(tell) {
                Ok(mover) => Ok(Work::new(mover, dropbar::Process::default())),
                Err(why) => Err(why),
            };
            if let Ok(work) = &mut work {
                work.settings(&Settings::load());
            }
            while let Ok(ask) = todo.recv() {
                match (ask, &mut work) {
                    (Ask::Place(place, wait), work) => {
                        std::thread::sleep(wait);
                        let done = work.as_mut().map_err(|why| why.clone()).and_then(|w| w.arrange(place));
                        if let Err(why) = done {
                            platform::notify("The window stayed where it was", &why);
                        }
                    }
                    (Ask::News(news), Ok(work)) => work.news(news, Instant::now()),
                    (Ask::Settings, Ok(work)) => work.settings(&Settings::load()),
                    (Ask::Stop(done), work) => {
                        if let Ok(work) = work {
                            work.stop();
                        }
                        let _ = done.send(());
                    }
                    (_, Err(_)) => {}
                }
            }
        });
        Arranger { asks }
    }

    /// Arrange the window in front, after `wait`.
    pub fn place(&self, place: &'static Place, wait: Duration) {
        let _ = self.asks.send(Ask::Place(place, wait));
    }

    /// The settings changed.
    pub fn reload(&self) {
        let _ = self.asks.send(Ask::Settings);
    }

    /// Before the helper stops: take back what the window manager does for it.
    pub fn stop(&self) {
        let (done, wait) = mpsc::channel();
        let _ = self.asks.send(Ask::Stop(done));
        let _ = wait.recv_timeout(Duration::from_secs(2));
    }
}

/// A window ForgeBar moved, so it can be put back.
struct Moved {
    id: String,
    before: Rect,
    ours: Rect,
}

/// Whether a window is where it was put, and the person did not move it since.
fn is_still(moved: &Moved, window: &Window) -> bool {
    moved.ours.min.distance(window.frame.min) <= SAME_SPOT
}

/// How many windows are remembered for that.
const MEMORY: usize = 50;

/// Window managers round positions a little.
const SAME_SPOT: f32 = 4.0;

/// The bar opens when the pointer comes this close to the top of the free room, in points.
const OPENS: f32 = 40.0;
/// And closes this far below the bar.
const CLOSES: f32 = 70.0;
/// Drags that start at the top and leave at once never show it.
const HESITATION: Duration = Duration::from_millis(250);
/// In this upper share of the screen the bar gets ready, because its window takes a moment.
const GETS_READY: f32 = 0.35;

/// A drag in progress.
struct Dragging {
    since: Instant,
    areas: Vec<Area>,
    /// The area whose bar is open.
    open: Option<(usize, Bar, Room)>,
    spot: Option<Spot>,
}

struct Work<O: Overlay> {
    mover: Box<dyn Mover>,
    overlay: O,
    gap: f32,
    bar: bool,
    moved: VecDeque<Moved>,
    drag: Option<Dragging>,
}

impl<O: Overlay> Work<O> {
    fn new(mover: Box<dyn Mover>, overlay: O) -> Self {
        Work { mover, overlay, gap: 0.0, bar: false, moved: VecDeque::new(), drag: None }
    }

    fn settings(&mut self, s: &Settings) {
        self.gap = s.windows.gap.points();
        if s.windows.drop_bar != self.bar {
            self.bar = s.windows.drop_bar;
            self.mover.watch(self.bar);
        }
    }

    fn stop(&mut self) {
        self.mover.watch(false);
        self.overlay.close();
    }

    /// Put the window in front at `place`.
    fn arrange(&mut self, place: &'static Place) -> Result<(), String> {
        let window = self.mover.front()?;
        if place.goal == Goal::Back {
            // macOS only names the program, so the window that is still where it was put goes first.
            let (same, still) = (|m: &Moved| m.id == window.id, |m: &Moved| m.id == window.id && is_still(m, &window));
            let at = self.moved.iter().rposition(still).or_else(|| self.moved.iter().rposition(same)).ok_or("ForgeBar has not moved this window.")?;
            let before = self.moved[at].before;
            self.mover.put(&window, before)?;
            self.moved.remove(at);
            return Ok(());
        }
        let to = zones::target(place, window.frame, &self.mover.areas(), self.gap)?;
        self.put(&window, to)
    }

    fn put(&mut self, window: &Window, to: Rect) -> Result<(), String> {
        self.mover.put(window, to)?;
        // From one place to the next, the way back still leads to where the person had it.
        let known = self.moved.iter().rposition(|m| m.id == window.id && is_still(m, window)).and_then(|at| self.moved.remove(at));
        let before = known.map_or(window.frame, |m| m.before);
        self.moved.push_back(Moved { id: window.id.clone(), before, ours: to });
        if self.moved.len() > MEMORY {
            self.moved.pop_front();
        }
        Ok(())
    }

    fn news(&mut self, news: News, now: Instant) {
        match news {
            News::Restarted => self.mover.watch(self.bar),
            News::Drag(_) if !self.bar => {}
            News::Drag(Drag::Moving(at)) => self.dragged_to(at, now),
            News::Drag(Drag::Ended) => self.drag_over(),
            News::Drag(Drag::Dropped { window, at }) => {
                self.dragged_to(at, now);
                let chosen = self.drag.as_ref().and_then(|d| {
                    let (i, _, _) = d.open.as_ref()?;
                    let area = &d.areas[*i];
                    Some(zones::frame(d.spot?.place.part(area.upright())?, area.work, self.gap * area.unit))
                });
                self.drag_over();
                if let Some(Err(why)) = chosen.map(|to| self.put(&window, to)) {
                    platform::notify("The window stayed where it was", &why);
                }
            }
        }
    }

    fn drag_over(&mut self) {
        self.drag = None;
        self.overlay.close();
    }

    fn dragged_to(&mut self, at: Pos2, now: Instant) {
        if self.drag.is_none() {
            self.drag = Some(Dragging { since: now, areas: self.mover.areas(), open: None, spot: None });
        }
        let Some(drag) = &mut self.drag else { return };
        let Some(i) = zones::area_at(at, &drag.areas) else { return };
        let area = &drag.areas[i];
        let p = ((at - area.screen.min) / area.unit).to_pos2();
        let room = Room::of(area, self.gap);
        let was_open = drag.open.as_ref().is_some_and(|(open, _, _)| *open == i);
        let stays = drag.open.as_ref().filter(|(open, _, _)| *open == i).is_some_and(|(_, bar, _)| p.y < bar.rect.bottom() + CLOSES);
        let opens = p.y < room.work.top() + OPENS && now.duration_since(drag.since) >= HESITATION;
        if stays || opens {
            if !was_open {
                drag.open = Some((i, Bar::new(&room), room));
            }
            let spot = drag.open.as_ref().and_then(|(_, bar, _)| bar.spot_at(p));
            if !was_open || spot != drag.spot {
                drag.spot = spot;
                self.overlay.show(&area.id, &room, true, spot);
            }
        } else if was_open || (drag.open.is_some()) {
            (drag.open, drag.spot) = (None, None);
            self.overlay.show(&area.id, &room, false, None);
        } else if p.y < area.screen.height() / area.unit * GETS_READY {
            self.overlay.show(&area.id, &room, false, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Vec2;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h))
    }

    /// Two screens and one window, with a note of everything that was asked.
    #[derive(Clone)]
    struct Fake(Rc<RefCell<(Window, Vec<String>)>>);

    impl Mover for Fake {
        fn front(&mut self) -> Result<Window, String> {
            Ok(self.0.borrow().0.clone())
        }
        fn areas(&mut self) -> Vec<Area> {
            let area = |id: &str, x: f32| Area { id: id.into(), screen: rect(x, 0.0, 1600.0, 900.0), work: rect(x, 0.0, 1600.0, 860.0), unit: 1.0 };
            vec![area("one", 0.0), area("two", 1600.0)]
        }
        fn put(&mut self, _: &Window, to: Rect) -> Result<(), String> {
            self.0.borrow_mut().0.frame = to;
            Ok(())
        }
        fn watch(&mut self, on: bool) {
            self.0.borrow_mut().1.push(format!("watch {on}"));
        }
    }

    impl Overlay for Fake {
        fn show(&mut self, screen: &str, _: &Room, open: bool, spot: Option<Spot>) {
            self.0.borrow_mut().1.push(format!("{screen} {} {}", if open { "open" } else { "ready" }, spot.map_or("-", |s| s.place.id)));
        }
        fn close(&mut self) {
            self.0.borrow_mut().1.push("close".into());
        }
    }

    const HOME: Rect = Rect { min: Pos2::new(200.0, 300.0), max: Pos2::new(900.0, 800.0) };

    fn start() -> (Fake, Work<Fake>) {
        let fake = Fake(Rc::new(RefCell::new((Window { id: "w".into(), frame: HOME }, Vec::new()))));
        let mut work = Work::new(Box::new(fake.clone()), fake.clone());
        work.bar = true;
        (fake, work)
    }

    fn go(work: &mut Work<Fake>, id: &str) -> Result<(), String> {
        work.arrange(Place::find(id).unwrap())
    }

    #[test]
    fn a_window_goes_back_to_where_the_person_had_it() {
        let (fake, mut work) = start();
        let frame = || fake.0.borrow().0.frame;
        assert!(go(&mut work, "back").is_err(), "nothing to go back to");
        for id in ["left-half", "right-half", "next-screen"] {
            go(&mut work, id).unwrap();
        }
        assert_eq!(frame(), rect(2400.0, 0.0, 800.0, 860.0));
        go(&mut work, "back").unwrap();
        assert_eq!(frame(), HOME);
        // Moved by hand in between: that is the new home.
        go(&mut work, "fill").unwrap();
        fake.0.borrow_mut().0.frame = rect(50.0, 60.0, 500.0, 400.0);
        go(&mut work, "fill").unwrap();
        go(&mut work, "back").unwrap();
        assert_eq!(frame(), rect(50.0, 60.0, 500.0, 400.0));
    }

    #[test]
    fn the_memory_has_an_end() {
        let (fake, mut work) = start();
        for i in 0..MEMORY + 20 {
            fake.0.borrow_mut().0.id = i.to_string();
            go(&mut work, "fill").unwrap();
        }
        assert_eq!(work.moved.len(), MEMORY);
    }

    #[test]
    fn dragging_to_the_top_offers_places_and_dropping_takes_one() {
        let (fake, mut work) = start();
        let t0 = Instant::now();
        let room = Room::of(&work.mover.areas()[1], 0.0);
        let bar = Bar::new(&room);
        let zone = bar.cards[1].zones[1].1.center() + Vec2::new(1600.0, 0.0);
        let mut moves = |x: f32, y: f32, ms: u64| work.news(News::Drag(Drag::Moving(Pos2::new(x, y))), t0 + Duration::from_millis(ms));
        moves(2000.0, 700.0, 0);
        moves(2000.0, 200.0, 100);
        moves(2000.0, 20.0, 200);
        moves(2000.0, 15.0, 400);
        moves(zone.x, zone.y, 500);
        moves(zone.x + 1.0, zone.y, 510);
        work.news(News::Drag(Drag::Dropped { window: Window { id: "w".into(), frame: HOME }, at: zone }), t0 + Duration::from_millis(600));
        assert_eq!(fake.0.borrow().1, ["two ready -", "two ready -", "two open -", "two open right-half", "close"]);
        assert_eq!(fake.0.borrow().0.frame, rect(2400.0, 0.0, 800.0, 860.0));
        go(&mut work, "back").unwrap();
        assert_eq!(fake.0.borrow().0.frame, HOME);
    }

    #[test]
    fn dropping_elsewhere_or_leaving_the_bar_moves_nothing() {
        let (fake, mut work) = start();
        let t0 = Instant::now();
        let later = t0 + Duration::from_secs(1);
        let dropped = |at| News::Drag(Drag::Dropped { window: Window { id: "w".into(), frame: HOME }, at });
        work.news(News::Drag(Drag::Moving(Pos2::new(800.0, 500.0))), t0);
        work.news(News::Drag(Drag::Moving(Pos2::new(800.0, 5.0))), later);
        work.news(News::Drag(Drag::Moving(Pos2::new(800.0, 400.0))), later);
        assert_eq!(fake.0.borrow().1, ["one open -", "one ready -"]);
        work.news(dropped(Pos2::new(800.0, 400.0)), later);
        // At the top but beside the bar.
        work.news(News::Drag(Drag::Moving(Pos2::new(20.0, 500.0))), t0);
        work.news(dropped(Pos2::new(20.0, 5.0)), later);
        assert_eq!(fake.0.borrow().0.frame, HOME);
        work.bar = false;
        fake.0.borrow_mut().1.clear();
        work.news(News::Drag(Drag::Moving(Pos2::new(800.0, 5.0))), later);
        assert!(fake.0.borrow().1.is_empty(), "switched off means off");
    }
}
