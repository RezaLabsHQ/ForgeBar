//! Finding things by typing part of their name.
//!
//! Matching is done by nucleo, the matcher of the Helix editor. ForgeBar turns its points
//! into one number per item: how close the best field comes to a perfect match, times what
//! that field is worth, plus a little for things used often.

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{chars, Config, Matcher, Utf32Str};
use std::cmp::Reverse;

/// Something the search bar can find.
pub trait Searchable {
    /// The texts to look in, each with what a match there is worth.
    fn fields(&self) -> Vec<(&str, f32)>;
}

/// Matches further from perfect than this are noise.
const CLOSE_ENOUGH: f32 = 0.72;
/// How much it counts that the typed text covers the whole field.
const WHOLE_FIELD: f32 = 0.2;

struct Query {
    pattern: Pattern,
    matcher: Matcher,
    perfect: f32,
    letters: f32,
}

impl Query {
    fn new(text: &str) -> Option<Query> {
        let text = fold(text.trim());
        let mut config = Config::DEFAULT;
        config.prefer_prefix = true;
        let mut matcher = Matcher::new(config);
        let pattern = Pattern::new(&text, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
        // The typed text is its own best match, so its points are the most anything can get.
        let perfect = pattern.score(Utf32Str::new(&text, &mut Vec::new()), &mut matcher)?;
        (perfect > 0).then(|| Query { pattern, matcher, perfect: perfect as f32, letters: text.chars().count() as f32 })
    }

    fn closeness(&mut self, field: &str) -> Option<f32> {
        let points = self.pattern.score(Utf32Str::new(field, &mut Vec::new()), &mut self.matcher)?;
        let close = (points as f32 / self.perfect).min(1.0);
        let share = (self.letters / field.chars().count() as f32).min(1.0);
        (close >= CLOSE_ENOUGH).then_some(close + WHOLE_FIELD * share)
    }
}

/// The items that match, best first. `extra` adds to an item's score; equal items keep their order.
pub fn find<'a, T: Searchable>(typed: &str, items: impl IntoIterator<Item = &'a T>, extra: impl Fn(&T) -> f32) -> Vec<&'a T> {
    let Some(mut query) = Query::new(typed) else { return Vec::new() };
    let mut hits: Vec<(f32, &T)> = items
        .into_iter()
        .filter_map(|item| {
            let best = item.fields().into_iter().filter_map(|(text, worth)| Some(query.closeness(text)? * worth)).reduce(f32::max)?;
            Some((best + extra(item), item))
        })
        .collect();
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    hits.into_iter().map(|(_, item)| item).collect()
}

/// Lower case, without accents.
fn fold(text: &str) -> String {
    text.chars().map(|c| chars::to_lower_case(chars::normalize(c))).collect()
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub enum Piece {
    /// Length first, so that long numbers compare without overflowing.
    Number(usize, String),
    Text(String),
}

/// Sorts names the way people do: "Disk 2" before "Disk 10", "Émile" next to "Emil".
pub fn name_order(name: &str) -> Vec<Piece> {
    let folded = fold(name);
    let mut rest = folded.as_str();
    let mut pieces = Vec::new();
    while let Some(first) = rest.chars().next() {
        let digits = first.is_ascii_digit();
        let end = rest.find(|c: char| c.is_ascii_digit() != digits).unwrap_or(rest.len());
        let (piece, tail) = rest.split_at(end);
        pieces.push(if digits {
            let number = piece.trim_start_matches('0');
            Piece::Number(number.len(), number.to_string())
        } else {
            Piece::Text(piece.to_string())
        });
        rest = tail;
    }
    pieces
}

/// Newest first, for sorting by time.
pub fn newest(time: i64) -> Reverse<i64> {
    Reverse(time)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Named(&'static str, &'static str);
    impl Searchable for Named {
        fn fields(&self) -> Vec<(&str, f32)> {
            vec![(self.0, 1.0), (self.1, 0.8)]
        }
    }

    const APPS: [Named; 9] = [
        Named("Calendar", "events"),
        Named("LibreOffice Calc", "spreadsheet"),
        Named("LibreOffice Writer", "word"),
        Named("KCalc", "calculator"),
        Named("Firefox", "browser"),
        Named("Files", "folders"),
        Named("Visual Studio Code", "editor"),
        Named("Émile", ""),
        Named("Clipboard", "copy"),
    ];

    fn names(typed: &str) -> Vec<&'static str> {
        find(typed, &APPS, |_| 0.0).into_iter().map(|n| n.0).collect()
    }

    #[test]
    fn the_obvious_result_comes_first() {
        for (typed, want) in [("fire", "Firefox"), ("FILES", "Files"), ("fil", "Files"), ("vsc", "Visual Studio Code"), ("code", "Visual Studio Code"), ("clip", "Clipboard"), ("writer", "LibreOffice Writer"), ("calc libre", "LibreOffice Calc"), ("emile", "Émile"), ("émile", "Émile"), ("browser", "Firefox")] {
            assert_eq!(names(typed).first(), Some(&want), "{typed}: {:?}", names(typed));
        }
    }

    #[test]
    fn scattered_letters_are_not_a_match() {
        assert!(names("rfwt").is_empty(), "{:?}", names("rfwt"));
        assert!(names("zzz").is_empty() && names("").is_empty() && names("  ").is_empty());
    }

    #[test]
    fn often_used_things_win_a_close_race() {
        let boosted = find("cal", &APPS, |n| if n.0 == "KCalc" { 0.25 } else { 0.0 });
        assert!(names("cal").len() >= 3);
        assert_eq!((names("cal")[0], boosted[0].0), ("Calendar", "KCalc"));
    }

    #[test]
    fn names_sort_like_people_do() {
        let mut v = vec!["Disk 10", "disk 2", "Émile", "Emil", "Zoo", "disk 02b", "9", "99999999999999999999999999999"];
        v.sort_by_cached_key(|n| name_order(n));
        assert_eq!(v, ["9", "99999999999999999999999999999", "disk 2", "disk 02b", "Disk 10", "Emil", "Émile", "Zoo"]);
    }
}
