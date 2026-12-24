//! What people open often and lately, so it can move up.
//!
//! The rule is the one zoxide uses for folders: count the visits, and let the count weigh
//! more or less depending on how long ago the last one was. Old counts fade as new ones come in.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const FILE: &str = "usage.json";
const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
/// Once all visits add up to more than this, every count shrinks a little.
const ROOM: f64 = 2000.0;

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Visits {
    count: f64,
    last: i64,
}

impl Visits {
    fn weight(&self, now: i64) -> f64 {
        let recency = match now - self.last {
            age if age <= HOUR => 4.0,
            age if age <= DAY => 2.0,
            age if age <= 7 * DAY => 0.5,
            _ => 0.25,
        };
        self.count * recency
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(transparent)]
pub struct Usage(HashMap<String, Visits>);

impl Usage {
    pub fn load() -> Usage {
        crate::store::load(FILE)
    }

    pub fn knows(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// 0 for something never used, coming closer to 1 the more it is used.
    pub fn share(&self, key: &str) -> f32 {
        let weight = self.0.get(key).map_or(0.0, |v| v.weight(crate::store::now_i64()));
        (weight / (weight + 6.0)) as f32
    }

    /// The most used keys that start with `prefix`, best first.
    pub fn top(&self, prefix: &str) -> Vec<&str> {
        let now = crate::store::now_i64();
        let mut keys: Vec<(&str, f64)> = self.0.iter().filter(|(k, _)| k.starts_with(prefix)).map(|(k, v)| (k.as_str(), v.weight(now))).collect();
        keys.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        keys.into_iter().map(|(k, _)| k).collect()
    }

    fn add(&mut self, key: &str, now: i64) {
        let v = self.0.entry(key.to_string()).or_insert(Visits { count: 0.0, last: now });
        v.count += 1.0;
        v.last = now;
        let total: f64 = self.0.values().map(|v| v.count).sum();
        if total > ROOM {
            let shrink = 0.9 * ROOM / total;
            self.0.retain(|_, v| {
                v.count *= shrink;
                v.count >= 0.5
            });
        }
    }

    pub fn visit(&mut self, key: &str) {
        *self = crate::store::update(FILE, |u: &mut Usage| u.add(key, crate::store::now_i64()));
    }

    pub fn forget(&mut self, key: &str) {
        *self = crate::store::update(FILE, |u: &mut Usage| {
            u.0.remove(key);
        });
    }

    pub fn forget_all() {
        crate::store::save(FILE, &Usage::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequent_and_recent_things_lead() {
        let now = crate::store::now_i64();
        let mut u = Usage::default();
        for _ in 0..20 {
            u.add("app:old", now - 30 * DAY);
        }
        for _ in 0..3 {
            u.add("app:today", now - 2 * HOUR);
        }
        u.add("file:now", now);
        assert_eq!(u.top(""), ["app:today", "app:old", "file:now"]);
        assert_eq!(u.top("file:"), ["file:now"]);
        assert_eq!(u.share("app:never"), 0.0);
        assert!(u.share("app:today") > u.share("file:now") && u.share("app:today") < 1.0);
    }

    #[test]
    fn counts_stay_bounded() {
        let mut u = Usage::default();
        for i in 0..6000 {
            u.add(&format!("app:{}", i % 300), 1_000_000);
        }
        assert!(u.0.values().map(|v| v.count).sum::<f64>() <= ROOM + 1.0);
        assert!(!u.0.is_empty());
    }
}
