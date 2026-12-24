//! The emoji list.

use crate::search::Searchable;

#[derive(Clone, Debug)]
pub struct Emoji {
    pub symbol: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    /// Other names, such as "thumbsup".
    pub nicknames: Vec<String>,
}

impl Searchable for Emoji {
    fn fields(&self) -> Vec<(&str, f32)> {
        let names = self.nicknames.iter().map(|n| (n.as_str(), 0.95));
        std::iter::once((self.name, 1.0)).chain(names).collect()
    }
}

fn group_name(group: emojis::Group) -> &'static str {
    use emojis::Group::*;
    match group {
        SmileysAndEmotion => "Faces and feelings",
        PeopleAndBody => "People",
        AnimalsAndNature => "Animals and nature",
        FoodAndDrink => "Food and drink",
        TravelAndPlaces => "Travel and places",
        Activities => "Activities",
        Objects => "Objects",
        Symbols => "Symbols",
        Flags => "Flags",
    }
}

pub fn all() -> Vec<Emoji> {
    emojis::iter()
        .map(|e| Emoji { symbol: e.as_str(), name: e.name(), group: group_name(e.group()), nicknames: e.shortcodes().map(|s| s.replace('_', " ")).collect() })
        .collect()
}

/// "U+1F44D" and the like, without the character that only asks for color.
pub fn code_points(symbol: &str) -> String {
    symbol.chars().filter(|c| *c != '\u{fe0f}').map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn emoji_are_found_by_name_and_nickname() {
        let all = super::all();
        for (typed, want) in [("thumbs up", "👍"), ("fire", "🔥"), ("grinning", "😀"), ("red heart", "❤️")] {
            let hits = crate::search::find(typed, &all, |_| 0.0);
            assert!(hits.iter().take(3).any(|e| e.symbol == want), "{typed}: {:?}", hits.iter().take(3).map(|e| e.name).collect::<Vec<_>>());
        }
        assert_eq!(super::code_points("❤️"), "U+2764");
    }
}
