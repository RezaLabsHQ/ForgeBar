use crate::hotkey::Shortcuts;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeChoice {
    Dark,
    Light,
    System,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Corners {
    Sharp,
    Soft,
    Round,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    Comfortable,
    Compact,
}

/// The screen the launcher opens on.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub enum ScreenChoice {
    InUse,
    Main,
    /// A `screens::Screen::id`.
    Named(String),
}

/// Where on that screen it opens.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    Top,
    /// A little above the center.
    Upper,
    Center,
    /// Where the person last dragged it.
    Dragged,
}

/// How the launcher looks. Everything here is a choice on Settings > Appearance.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Look {
    /// A name from `theme::ACCENTS`, or a custom "#RRGGBB".
    pub accent: String,
    pub glass: bool,
    /// How solid the glass is, `theme::MIN_OPACITY` to 1.0.
    pub opacity: f32,
    pub corners: Corners,
    pub density: Density,
    pub colored_icons: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look { accent: "Ember".into(), glass: true, opacity: 0.8, corners: Corners::Round, density: Density::Comfortable, colored_icons: false }
    }
}

/// Room left around windows that ForgeBar puts somewhere.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gap {
    None,
    Small,
    Large,
}

impl Gap {
    pub fn points(self) -> f32 {
        match self {
            Gap::None => 0.0,
            Gap::Small => 8.0,
            Gap::Large => 16.0,
        }
    }
}

/// How windows are arranged. The keys for it are among the other shortcuts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct WindowSettings {
    pub gap: Gap,
    /// Show places at the top of the screen while a window is dragged there.
    pub drop_bar: bool,
}

impl Default for WindowSettings {
    fn default() -> Self {
        // Windows 11 shows its own there.
        WindowSettings { gap: Gap::None, drop_bar: !cfg!(windows) }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AiSettings {
    pub base_url: String,
    /// Only used where the system has no keychain (see `secrets`).
    pub api_key: String,
    pub key_in_keychain: bool,
    pub model: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        AiSettings {
            base_url: "https://api.openai.com/v1".into(),
            api_key: String::new(),
            key_in_keychain: false,
            model: "gpt-4o-mini".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub look: Look,
    /// Compact mode: only the search field shows until something is typed.
    pub compact_mode: bool,
    pub launch_at_login: bool,
    pub autostart_written: bool,
    pub first_run_done: bool,
    /// How long the clipboard list keeps things that are not pinned.
    pub keep_days: u32,
    pub clipboard_enabled: bool,
    pub file_search_roots: Vec<String>,
    pub file_search_hidden: bool,
    /// `items::ToolInfo::id`s that search leaves out.
    pub hidden_tools: Vec<String>,
    /// By `items::ToolInfo::id`.
    pub aliases: HashMap<String, String>,
    pub pinned_emoji: Vec<String>,
    pub ai: AiSettings,
    /// Keys that work everywhere, by what they open.
    pub shortcuts: Shortcuts,
    pub windows: WindowSettings,
    pub screen: ScreenChoice,
    pub spot: Spot,
    /// For `Spot::Dragged`: points from the screen's top left corner.
    pub dragged_to: Option<[f32; 2]>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeChoice::Dark,
            look: Look::default(),
            compact_mode: false,
            launch_at_login: true,
            autostart_written: false,
            first_run_done: false,
            keep_days: 30,
            clipboard_enabled: true,
            file_search_roots: Vec::new(),
            file_search_hidden: false,
            hidden_tools: Vec::new(),
            aliases: HashMap::new(),
            pinned_emoji: Vec::new(),
            ai: AiSettings::default(),
            shortcuts: Shortcuts::default(),
            windows: WindowSettings::default(),
            screen: ScreenChoice::InUse,
            spot: Spot::Upper,
            dragged_to: None,
        }
    }
}

pub const FILE: &str = "settings.json";

impl Settings {
    pub fn load() -> Settings {
        crate::store::load(FILE)
    }

    pub fn update(f: impl FnOnce(&mut Settings)) -> Settings {
        crate::store::update(FILE, f)
    }

    pub fn search_roots(&self) -> Vec<std::path::PathBuf> {
        if self.file_search_roots.is_empty() {
            vec![crate::store::home_dir()]
        } else {
            self.file_search_roots.iter().map(std::path::PathBuf::from).collect()
        }
    }

    pub fn is_dark(&self) -> bool {
        match self.theme {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => crate::platform::system_prefers_dark(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey;

    #[test]
    fn settings_from_older_versions_still_load() {
        let old = r#"{"theme":"Light","compact_mode":true,"aliases":{"ask-ai":"ai"},"ai":{"base_url":"https://x/v1","api_key":"k","model":"m"},"window_pos":[5,5],"last_monitor":[9,9]}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert!(s.theme == ThemeChoice::Light && s.compact_mode && s.look == Look::default());
        assert!(s.screen == ScreenChoice::InUse && s.spot == Spot::Upper);
        assert!(s.shortcuts.get(hotkey::OPEN).is_some(), "Alt+Space keeps opening it");
        assert_eq!((s.ai.api_key.as_str(), s.ai.key_in_keychain), ("k", false));
    }
}
