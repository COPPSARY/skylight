//! One click for several things, and a second one that puts them back as they were.

use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Its name, its sign, and what it switches on.
pub const NAMED: [(&str, char, &[&str]); 3] =
    [("focus", '\u{f272}', &["timer", "quiet"]), ("meeting", '\u{e716}', &["quiet", "awake"]), ("movie", '\u{e8b2}', &["quiet", "dim", "awake"])];

/// What one of the user's own can switch on, and what that is called.
pub const PARTS: [(&str, &str); 6] =
    [("quiet", "Quiet"), ("awake", "Awake"), ("night", "Night light"), ("dark", "Dark"), ("timer", "Timer"), ("dim", "Dimmed")];

/// How bright the screen is for `dim`, unless it is darker already.
pub const DIM: f64 = 0.3;

/// What it switches on. One of the user's own has that in its name.
pub fn parts(id: &str) -> Vec<&'static str> {
    if let Some(own) = id.strip_prefix("own=") {
        return PARTS.iter().map(|p| p.0).filter(|p| own.split('+').any(|o| o == *p)).collect();
    }
    NAMED.iter().find(|n| n.0 == id).map_or(vec![], |n| n.2.to_vec())
}

/// One that switches on all of these.
pub fn own(on: &[&str]) -> String {
    format!("own={}", on.join("+"))
}

pub fn says(id: &str) -> String {
    let on = parts(id);
    let all: Vec<&str> = PARTS.iter().filter(|p| on.contains(&p.0)).map(|p| p.1).collect();
    all.join(", ")
}

pub fn name(id: &str) -> String {
    let mut all = id.chars();
    match NAMED.iter().any(|n| n.0 == id) {
        true => all.next().map(|c| c.to_uppercase().chain(all).collect()).unwrap_or_default(),
        false => "My moment".into(),
    }
}

pub fn sign(id: &str) -> char {
    NAMED.iter().find(|n| n.0 == id).map_or('\u{e734}', |n| n.1)
}

/// Those that are on, each with how things were before.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moments(BTreeMap<String, BTreeMap<String, f64>>);

/// Something to switch, and to what. 0 is off and 1 on, and `dim` is how bright.
pub type Set = (String, f64);

impl Moments {
    pub fn on(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }

    /// Whether one of them needs this.
    pub fn needs(&self, part: &str) -> bool {
        self.0.values().any(|m| m.contains_key(part))
    }

    /// Starts it. `now` says how something is, or None if this computer has no such thing.
    pub fn begin(&mut self, id: &str, now: impl Fn(&str) -> Option<f64>) -> Vec<Set> {
        let mut before = BTreeMap::new();
        let mut all = vec![];
        for part in parts(id) {
            let Some(was) = now(part) else { continue };
            before.insert(part.to_string(), was);
            let to = if part == "dim" { DIM.min(was) } else { 1.0 };
            if to != was {
                all.push((part.to_string(), to));
            }
        }
        if !before.is_empty() {
            self.0.insert(id.into(), before);
        }
        all
    }

    /// Ends it, and says what has to go back. What was changed by hand since then stays,
    /// and what another one needs goes back once that ends.
    pub fn end(&mut self, id: &str, now: impl Fn(&str) -> Option<f64>) -> Vec<Set> {
        let mut all = vec![];
        for (part, was) in self.0.remove(id).unwrap_or_default() {
            if let Some(other) = self.0.values_mut().find_map(|m| m.get_mut(&part)) {
                // For `dim` the brighter one is how it was before both.
                *other = if part == "dim" { other.max(was) } else { other.min(was) };
                continue;
            }
            let set = if part == "dim" { DIM.min(was) } else { 1.0 };
            let same = now(&part).is_some_and(|n| (n - set).abs() < 0.03);
            if same && set != was {
                all.push((part, was));
            }
        }
        all
    }

    /// Kept, so that they can end after the dock was started again.
    pub fn write(&self) -> Value {
        json!(self.0)
    }

    pub fn read(v: &Value) -> Self {
        Self(serde_json::from_value(v.clone()).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Computer(RefCell<BTreeMap<String, f64>>);

    impl Computer {
        fn new() -> Self {
            Self(RefCell::new([("quiet", 0.0), ("awake", 0.0), ("night", 1.0), ("dark", 1.0), ("timer", 0.0), ("dim", 0.8)].map(|p| (p.0.into(), p.1)).into()))
        }
        fn now(&self, part: &str) -> Option<f64> {
            self.0.borrow().get(part).copied()
        }
        fn set(&self, all: Vec<Set>) {
            self.0.borrow_mut().extend(all);
        }
    }

    #[test]
    fn everything_goes_back_to_how_it_was() {
        let ids = ["focus".to_string(), "meeting".into(), "movie".into(), own(&["night", "quiet", "dim"])];
        // All ways to begin and end two of them, also with the dock ended in between.
        for a in &ids {
            for b in &ids {
                for first in [a, b] {
                    let (pc, mut m) = (Computer::new(), Moments::default());
                    let before = pc.0.borrow().clone();
                    for id in [a, b] {
                        if !m.on().contains(id) {
                            let set = m.begin(id, |p| pc.now(p));
                            pc.set(set);
                        }
                    }
                    assert_eq!((pc.now("quiet"), pc.now("night")), (Some(1.0), Some(1.0)));
                    m = Moments::read(&m.write());
                    for id in [first, a, b] {
                        let set = m.end(id, |p| pc.now(p));
                        pc.set(set);
                    }
                    assert_eq!((pc.0.borrow().clone(), m.on().len()), (before, 0), "{a} and {b}, {first} ends first");
                }
            }
        }
    }

    #[test]
    fn what_was_changed_by_hand_stays() {
        let (pc, mut m) = (Computer::new(), Moments::default());
        let set = m.begin("movie", |p| pc.now(p));
        pc.set(set);
        assert_eq!(pc.now("dim"), Some(DIM));
        pc.set(vec![("dim".into(), 0.5)]);
        let back = m.end("movie", |p| pc.now(p));
        assert!(back.iter().all(|b| b.0 != "dim") && back.contains(&("quiet".into(), 0.0)));
    }

    #[test]
    fn it_leaves_out_what_there_is_not() {
        let mut m = Moments::default();
        assert_eq!(m.begin("meeting", |p| (p == "quiet").then_some(0.0)), [("quiet".to_string(), 1.0)]);
        assert!(m.needs("quiet") && !m.needs("awake"));
        assert!(Moments::default().begin("nonsense", |_| Some(0.0)).is_empty());
        assert_eq!(Moments::read(&json!([5])), Moments::default());
        assert_eq!((says("focus").as_str(), says(&own(&["dark", "quiet"])).as_str(), name("movie").as_str()), ("Quiet, Timer", "Quiet, Dark", "Movie"));
    }
}
