//! Keys that work everywhere, also while another app is in front: what they look like, how
//! they are saved, and the names each system has for them.
//!
//! What a shortcut opens is named by its item's key ("app:firefox.desktop"), so anything the
//! launcher lists can have one. ForgeBar itself goes by `OPEN`.

use eframe::egui::{self, Event, Key};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

/// The name of the shortcut that opens ForgeBar itself.
pub const OPEN: &str = "forgebar";

/// The most shortcuts the settings file can hold. More are never read.
const MOST: usize = 200;

/// A key and what is held with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows key, Super on Linux, Command on a Mac.
    pub system: bool,
    pub key: Key,
}

/// One key in the words of each system.
struct Names {
    label: String,
    /// The W3C code, which the Windows and macOS library reads.
    code: String,
    /// The X11 name, which GNOME reads, and its number.
    x11: String,
    keysym: u32,
    qt: i32,
}

fn names(key: Key) -> Option<Names> {
    let name = key.name();
    if let [c] = name.as_bytes() {
        if c.is_ascii_alphanumeric() {
            let kind = if c.is_ascii_digit() { "Digit" } else { "Key" };
            let lower = c.to_ascii_lowercase();
            return Some(Names { label: name.into(), code: format!("{kind}{name}"), x11: char::from(lower).into(), keysym: lower.into(), qt: (*c).into() });
        }
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(Names { label: name.into(), code: name.into(), x11: name.into(), keysym: 0xffbd + u32::from(n), qt: 0x0100_002f + i32::from(n) });
    }
    let (label, code, x11, keysym, qt) = match key {
        Key::Space => ("Space", "Space", "space", 0x20, 0x20),
        Key::Comma => (",", "Comma", "comma", 0x2c, 0x2c),
        Key::Minus => ("-", "Minus", "minus", 0x2d, 0x2d),
        Key::Period => (".", "Period", "period", 0x2e, 0x2e),
        Key::Equals => ("=", "Equal", "equal", 0x3d, 0x3d),
        Key::Semicolon => (";", "Semicolon", "semicolon", 0x3b, 0x3b),
        Key::Slash => ("/", "Slash", "slash", 0x2f, 0x2f),
        Key::Backslash => ("\\", "Backslash", "backslash", 0x5c, 0x5c),
        Key::OpenBracket => ("[", "BracketLeft", "bracketleft", 0x5b, 0x5b),
        Key::CloseBracket => ("]", "BracketRight", "bracketright", 0x5d, 0x5d),
        Key::Backtick => ("`", "Backquote", "grave", 0x60, 0x60),
        Key::Quote => ("'", "Quote", "apostrophe", 0x27, 0x27),
        Key::ArrowLeft => ("←", "ArrowLeft", "Left", 0xff51, 0x0100_0012),
        Key::ArrowUp => ("↑", "ArrowUp", "Up", 0xff52, 0x0100_0013),
        Key::ArrowRight => ("→", "ArrowRight", "Right", 0xff53, 0x0100_0014),
        Key::ArrowDown => ("↓", "ArrowDown", "Down", 0xff54, 0x0100_0015),
        Key::Enter => ("↵", "Enter", "Return", 0xff0d, 0x0100_0004),
        Key::Tab => ("Tab", "Tab", "Tab", 0xff09, 0x0100_0001),
        Key::Backspace => ("Backspace", "Backspace", "BackSpace", 0xff08, 0x0100_0003),
        Key::Insert => ("Ins", "Insert", "Insert", 0xff63, 0x0100_0006),
        Key::Delete => ("Del", "Delete", "Delete", 0xffff, 0x0100_0007),
        Key::Home => ("Home", "Home", "Home", 0xff50, 0x0100_0010),
        Key::End => ("End", "End", "End", 0xff57, 0x0100_0011),
        Key::PageUp => ("PgUp", "PageUp", "Page_Up", 0xff55, 0x0100_0016),
        Key::PageDown => ("PgDn", "PageDown", "Page_Down", 0xff56, 0x0100_0017),
        _ => return None,
    };
    Some(Names { label: label.into(), code: code.into(), x11: x11.into(), keysym, qt })
}

impl Combo {
    /// Control and Alt (Option on a Mac), which hardly any program uses together.
    pub const fn ctrl_alt(key: Key) -> Combo {
        Combo { ctrl: true, alt: true, shift: false, system: false, key }
    }

    pub const fn alt(key: Key) -> Combo {
        Combo { ctrl: false, ..Combo::ctrl_alt(key) }
    }

    /// Read "Ctrl+Alt+Left". None for anything that is not a usable shortcut.
    pub fn parse(text: &str) -> Option<Combo> {
        let (held, key) = text.rsplit_once('+').unwrap_or(("", text));
        let mut combo = Combo { ctrl: false, alt: false, shift: false, system: false, key: Key::from_name(key)? };
        for name in held.split('+').filter(|n| !n.is_empty()) {
            match name {
                "Ctrl" => combo.ctrl = true,
                "Alt" => combo.alt = true,
                "Shift" => combo.shift = true,
                "Super" => combo.system = true,
                _ => return None,
            }
        }
        combo.problem().is_none().then_some(combo)
    }

    /// Why these keys would be a bad shortcut, if so.
    pub fn problem(&self) -> Option<&'static str> {
        let function_key = self.key.name().strip_prefix('F').is_some_and(|n| !n.is_empty());
        if names(self.key).is_none() {
            return Some("This key cannot be used. Try a letter, a number or an arrow.");
        }
        if !(self.ctrl || self.alt || self.system || function_key) {
            return Some(if cfg!(target_os = "macos") { "Hold ⌃, ⌥ or ⌘ as well, or the key could not be typed any more." } else { "Hold Ctrl or Alt as well, or the key could not be typed any more." });
        }
        let main = if cfg!(target_os = "macos") { self.system && !self.ctrl } else { self.ctrl && !self.system };
        if main && !self.alt && !self.shift && matches!(self.key, Key::A | Key::C | Key::V | Key::X | Key::Z | Key::S) {
            return Some("Every app uses these keys for copying, pasting, saving or undoing.");
        }
        if self.alt && !self.ctrl && !self.shift && !self.system && matches!(self.key, Key::Tab | Key::F4) {
            return Some("Your system uses these keys for its windows.");
        }
        None
    }

    fn with_held(&self, [ctrl, alt, shift, system]: [&str; 4], key: &str) -> String {
        let held = [(self.ctrl, ctrl), (self.alt, alt), (self.shift, shift), (self.system, system)];
        held.iter().filter(|(on, _)| *on).map(|(_, name)| *name).chain([key]).collect()
    }

    /// One text for each key cap.
    pub fn labels(&self) -> Vec<String> {
        let held = if cfg!(target_os = "macos") {
            [(self.ctrl, "⌃"), (self.alt, "⌥"), (self.shift, "⇧"), (self.system, "⌘")]
        } else {
            [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.system, if cfg!(windows) { "Win" } else { "Super" })]
        };
        let key = names(self.key).map(|n| n.label).unwrap_or_default();
        held.iter().filter(|(on, _)| *on).map(|(_, name)| name.to_string()).chain([key]).collect()
    }

    /// As people write it: "Ctrl+Alt+Left", or "⌃⌥←" on a Mac.
    pub fn text(&self) -> String {
        self.labels().join(if cfg!(target_os = "macos") { " " } else { "+" }).replace('↵', "Enter")
    }

    /// What the person just pressed, taken out of this frame. Modifiers alone give nothing.
    pub fn pressed(ctx: &egui::Context) -> Option<Combo> {
        ctx.input_mut(|input| {
            let held = input.modifiers;
            let (at, key, m) = input.events.iter().enumerate().find_map(|(at, e)| match e {
                Event::Key { key, physical_key, pressed: true, repeat: false, modifiers } => {
                    // macOS registers the place of a key, the others what it types.
                    let typed = if cfg!(target_os = "macos") { physical_key.or(Some(*key)) } else { Some(*key).filter(|k| names(*k).is_some()).or(*physical_key) };
                    Some((at, typed?, *modifiers))
                }
                // egui turns these into what they usually do.
                Event::Copy => Some((at, Key::C, held)),
                Event::Cut => Some((at, Key::X, held)),
                Event::Paste(_) => Some((at, Key::V, held)),
                _ => None,
            })?;
            input.events.remove(at);
            Some(Combo { ctrl: m.ctrl, alt: m.alt, shift: m.shift, system: m.mac_cmd, key })
        })
    }

    /// For the library that listens on Windows and macOS, which reads "Alt+Shift+KeyA".
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    pub fn code(&self) -> String {
        self.with_held(["Ctrl+", "Alt+", "Shift+", "Super+"], &names(self.key).map(|n| n.code).unwrap_or_default())
    }

    /// For GNOME: "<Control><Alt>Left".
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub fn gnome(&self) -> String {
        self.with_held(["<Control>", "<Alt>", "<Shift>", "<Super>"], &names(self.key).map(|n| n.x11).unwrap_or_default())
    }

    /// The X11 number of the key.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub fn keysym(&self) -> u32 {
        names(self.key).map_or(0, |n| n.keysym)
    }

    /// For KDE: the key and the modifiers in one Qt number.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub fn qt(&self) -> i32 {
        let held = [(self.shift, 0x0200_0000), (self.ctrl, 0x0400_0000), (self.alt, 0x0800_0000), (self.system, 0x1000_0000)];
        held.iter().filter(|(on, _)| *on).fold(names(self.key).map_or(0, |n| n.qt), |all, (_, bit)| all | bit)
    }
}

/// What each shortcut opens.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcuts(BTreeMap<String, Combo>);

impl Default for Shortcuts {
    fn default() -> Self {
        Shortcuts(BTreeMap::from([(OPEN.to_string(), Combo::alt(Key::Space))]))
    }
}

impl Shortcuts {
    pub fn none() -> Shortcuts {
        Shortcuts(BTreeMap::new())
    }

    pub fn get(&self, item: &str) -> Option<Combo> {
        self.0.get(item).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, Combo)> {
        self.0.iter().map(|(item, combo)| (item.as_str(), *combo))
    }

    /// What `combo` opens now.
    pub fn owner(&self, combo: Combo) -> Option<&str> {
        self.iter().find(|(_, c)| *c == combo).map(|(item, _)| item)
    }

    /// Give `item` these keys. Whatever had them before goes without, and is returned.
    pub fn set(&mut self, item: &str, combo: Combo) -> Option<String> {
        let before = self.owner(combo).filter(|owner| *owner != item).map(str::to_string);
        if let Some(owner) = &before {
            self.0.remove(owner);
        }
        if self.0.len() < MOST || self.0.contains_key(item) {
            self.0.insert(item.into(), combo);
        }
        before
    }

    pub fn remove(&mut self, item: &str) {
        self.0.remove(item);
    }
}

impl Serialize for Shortcuts {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(self.iter().map(|(item, combo)| (item, combo.with_held(["Ctrl+", "Alt+", "Shift+", "Super+"], combo.key.name()))))
    }
}

impl<'de> Deserialize<'de> for Shortcuts {
    /// A shortcut that makes no sense is left out, so a slip in the file costs one shortcut
    /// and not all settings.
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let saved: BTreeMap<String, serde_json::Value> = Deserialize::deserialize(from)?;
        let mut all = Shortcuts::none();
        for (item, combo) in saved.iter().filter_map(|(item, keys)| Some((item, Combo::parse(keys.as_str()?)?))) {
            if all.owner(combo).is_none() {
                all.set(item, combo);
            }
        }
        Ok(all)
    }
}

/// What came of asking the system for the shortcuts. The helper tells the settings window.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Report {
    /// Items whose keys do not work, and why.
    pub problems: BTreeMap<String, String>,
    /// Something to know about this desktop.
    pub note: String,
    /// The desktop wants the person to agree first: show a button for it.
    pub needs_setup: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key that can be part of a shortcut.
    fn usable() -> impl Iterator<Item = Key> {
        Key::ALL.iter().copied().filter(|k| names(*k).is_some())
    }

    #[test]
    fn every_key_survives_saving_and_has_its_own_names() {
        let mut seen = std::collections::HashSet::new();
        for key in usable() {
            let mut all = Shortcuts::none();
            all.set("x", Combo { shift: true, system: true, ..Combo::ctrl_alt(key) });
            let back: Shortcuts = serde_json::from_str(&serde_json::to_string(&all).unwrap()).unwrap();
            assert_eq!(back, all, "{key:?}");
            let n = names(key).unwrap();
            assert!(seen.insert(n.code) & seen.insert(format!("x {}", n.keysym)) & seen.insert(format!("qt {}", n.qt)), "{key:?}");
        }
        assert!(seen.len() > 3 * 80);
    }

    #[test]
    fn systems_get_their_own_words() {
        let c = Combo::parse("Ctrl+Alt+Left").unwrap();
        assert_eq!((c.gnome().as_str(), c.code().as_str(), c.keysym(), c.qt()), ("<Control><Alt>Left", "Ctrl+Alt+ArrowLeft", 0xff51, 0x0d00_0012));
        let space = Shortcuts::default().get(OPEN).unwrap();
        assert_eq!((space.gnome().as_str(), space.qt(), space.keysym()), ("<Alt>space", 0x0800_0020, 0x20));
        assert_eq!(Combo::parse("F12").map(|c| (c.keysym(), c.qt())), Some((0xffc9, 0x0100_003b)));
    }

    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    fn the_hotkey_library_reads_every_key() {
        for key in usable() {
            assert!(Combo::ctrl_alt(key).code().parse::<global_hotkey::hotkey::HotKey>().is_ok(), "{key:?}");
        }
    }

    #[test]
    fn keys_people_type_with_are_refused() {
        for bad in ["A", "Shift+A", "Space", "Tab", "Alt+Tab", "Alt+F4", "Ctrl+Escape", "", "+", "Ctrl+", "Hyper+A", "Ctrl+Nope"] {
            assert_eq!(Combo::parse(bad), None, "{bad}");
        }
        let main = if cfg!(target_os = "macos") { "Super" } else { "Ctrl" };
        assert_eq!(Combo::parse(&format!("{main}+C")), None);
        for good in ["F6", "Ctrl+Shift+C", "Super+E", "Alt+Space", "Ctrl+Space"] {
            assert!(Combo::parse(good).is_some(), "{good}");
        }
    }

    #[test]
    fn a_slip_in_the_file_costs_one_shortcut() {
        let all: Shortcuts = serde_json::from_str(r#"{"app:a":"Ctrl+Alt+A","app:b":"nonsense","app:c":7,"app:d":"Ctrl+Alt+A"}"#).unwrap();
        assert_eq!(all.iter().map(|(item, _)| item).collect::<Vec<_>>(), ["app:a"]);
    }

    #[test]
    fn keys_open_one_thing_only() {
        let mut all = Shortcuts::default();
        assert_eq!(all.set("app:x", Combo::alt(Key::Space)).as_deref(), Some(OPEN));
        assert_eq!((all.get(OPEN), all.owner(Combo::alt(Key::Space))), (None, Some("app:x")));
        assert_eq!(all.set("app:x", Combo::ctrl_alt(Key::X)), None);
        assert_eq!(all.iter().count(), 1);
    }

    #[test]
    fn presses_are_read_as_they_arrive() {
        let press = |event, modifiers| {
            let ctx = egui::Context::default();
            ctx.input_mut(|i| {
                i.modifiers = modifiers;
                i.events.push(event);
            });
            Combo::pressed(&ctx).filter(|c| c.problem().is_none())
        };
        let held = egui::Modifiers { alt: true, ctrl: true, command: true, ..Default::default() };
        let key = |key, physical_key| Event::Key { key, physical_key, pressed: true, repeat: false, modifiers: held };
        assert_eq!(press(key(Key::F, Some(Key::F)), held), Some(Combo::ctrl_alt(Key::F)));
        // Shift turns 1 into !, and the key is still 1.
        assert_eq!(press(key(Key::Exclamationmark, Some(Key::Num1)), held), Some(Combo::ctrl_alt(Key::Num1)));
        assert_eq!(press(Event::Copy, held), Some(Combo::ctrl_alt(Key::C)));
        assert_eq!(press(key(Key::Escape, None), held), None);
    }
}
