//! Which plugins there are, which one is on show, and how each of them is. No
//! drawing here.

use crate::sources::plugins::controls::Control;
use crate::sources::plugins::{Card, Logo, On, What, LIMIT};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Only what takes longer than this is seen to be at work.
pub const SOON: Duration = Duration::from_millis(150);
/// Nothing is waited for longer than this. A run ends itself before.
const LATE: Duration = LIMIT.saturating_add(Duration::from_secs(3));

/// Why something is not as it should be.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// What it shows is from before, and may not be true any more. True if that goes on.
    Failed(String, bool),
    /// What was asked for was not done. All else is well.
    Refused(String),
    /// Nothing came back.
    Silent,
}

/// What was clicked and has no answer yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Busy {
    pub id: String,
    pub since: Instant,
    /// Another card came since, though not yet the answer.
    card: bool,
}

/// So many plugins can be on the bar.
const PINS: usize = 3;

#[derive(Clone, Debug)]
pub struct Entry {
    pub is: On,
    pub card: Option<Card>,
    /// It said something by now, if only that there is nothing.
    pub heard: bool,
    pub trouble: Option<Trouble>,
    /// When the card came, in seconds since 1970.
    pub at: i64,
    pub busy: Option<Busy>,
    /// What the user set just now, until the plugin tells how it is.
    pub set: Vec<(String, Value)>,
}

impl Entry {
    fn new(is: On) -> Self {
        Self { is, card: None, heard: false, trouble: None, at: 0, busy: None, set: vec![] }
    }

    /// It has something for the closed island.
    pub fn live(&self) -> bool {
        self.card.as_ref().is_some_and(|c| c.live) && !matches!(self.trouble, Some(Trouble::Failed(_, true)))
    }

    /// What it shows is from before it failed.
    pub fn old(&self) -> bool {
        matches!(self.trouble, Some(Trouble::Failed(..)))
    }

    pub fn failed(&self) -> bool {
        self.trouble.is_some()
    }

    /// What is at work long enough to say so.
    pub fn works(&self, now: Instant) -> Option<&str> {
        self.busy.as_ref().filter(|b| now.saturating_duration_since(b.since) >= SOON).map(|b| b.id.as_str())
    }

    /// How a control is now: as the user just set it, or else as the plugin says.
    pub fn value<'a>(&'a self, id: &str, now: &'a Value) -> &'a Value {
        self.set.iter().find(|s| s.0 == id).map_or(now, |s| &s.1)
    }

    pub fn logo(&self) -> Option<&Logo> {
        self.is.logo.as_ref()
    }

    fn control(&self, id: &str) -> Option<&Control> {
        self.card.as_ref()?.controls.iter().find(|c| matches!(c, Control::Set { id: i, .. } if i == id))
    }
}

/// Those that are on the bar once `id` was pinned, or taken off if it was. Of those that are
/// switched on only so many have room, so the one pinned first gives way.
pub fn pinned(pins: &[String], id: &str, on: impl Fn(&str) -> bool) -> Vec<String> {
    let mut all: Vec<String> = pins.iter().filter(|p| *p != id).cloned().collect();
    if all.len() == pins.len() {
        if all.iter().filter(|p| on(p)).count() >= PINS {
            let first = all.iter().position(|p| on(p));
            first.map(|at| all.remove(at));
        }
        all.push(id.into());
    }
    all
}

#[derive(Default)]
pub struct Deck {
    pub all: Vec<Entry>,
    /// The one on show, which may not be there yet.
    now: String,
}

impl Deck {
    pub fn at(&self) -> Option<usize> {
        self.all.iter().position(|e| e.is.id == self.now).or((!self.all.is_empty()).then_some(0))
    }

    pub fn entry(&self) -> Option<&Entry> {
        self.at().map(|at| &self.all[at])
    }

    pub fn entry_mut(&mut self) -> Option<&mut Entry> {
        self.at().map(|at| &mut self.all[at])
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.all.iter().find(|e| e.is.id == id)
    }

    /// Those that are switched on now. True when that changed anything.
    pub fn list(&mut self, on: Vec<On>) -> bool {
        if self.all.iter().map(|e| &e.is).eq(&on) {
            return false;
        }
        let mut old = std::mem::take(&mut self.all);
        self.all = on.into_iter().map(|is| match old.iter().position(|e| e.is.id == is.id) {
            Some(at) => Entry { is, ..old.swap_remove(at) },
            None => Entry::new(is),
        }).collect();
        true
    }

    /// What came of a run. True when that changed anything.
    pub fn news(&mut self, id: &str, what: What, answers: bool, time: i64) -> bool {
        let Some(e) = self.all.iter_mut().find(|e| e.is.id == id) else { return false };
        // A card that is about something else may still be on its way before the answer.
        let was = if answers { e.busy.take() } else { None };
        let mut changed = was.is_some();
        let settled = e.busy.is_none();
        changed |= !e.heard;
        e.heard = true;
        match what {
            What::Card(card) => {
                e.at = time;
                changed |= e.trouble.take_if(|t| matches!(t, Trouble::Failed(..)) || answers).is_some();
                if settled {
                    changed |= !e.set.is_empty();
                    e.set.clear();
                } else if let Some(b) = &mut e.busy {
                    b.card = true;
                }
                if e.card.as_ref() != Some(&*card) {
                    e.card = Some(*card);
                    changed = true;
                }
            }
            What::Nothing => {
                changed |= e.card.take().is_some() | e.trouble.take().is_some();
                e.set.clear();
            }
            What::Failed(why, goes_on) => {
                e.busy = None;
                e.set.clear();
                let new = Some(Trouble::Failed(why, goes_on));
                changed |= e.trouble != new;
                e.trouble = new;
            }
            What::Done(why) => {
                // How things are now was told before the answer.
                if was.is_some_and(|b| b.card) {
                    e.set.clear();
                }
                if let Some(why) = why {
                    e.set.clear();
                    e.trouble = Some(Trouble::Refused(why));
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn show(&mut self, id: &str) -> bool {
        let was = self.at();
        self.now = id.into();
        self.at() != was
    }

    /// Which one is wanted, also while it is not there.
    pub fn wanted(&self) -> &str {
        &self.now
    }

    /// To the next one or the one before. False at either end.
    pub fn turn(&mut self, by: isize) -> bool {
        let next = self.at().and_then(|at| at.checked_add_signed(by)).and_then(|at| self.all.get(at));
        let Some(next) = next else { return false };
        self.now = next.is.id.clone();
        true
    }

    /// The one that asked to be on the closed island, and is not on the bar already.
    pub fn closed(&self, on_bar: &[String]) -> Option<&Entry> {
        self.all.iter().find(|e| e.live() && !on_bar.contains(&e.is.id))
    }

    /// Something on the card on show was used. False while the last one has no answer.
    pub fn use_it(&mut self, id: &str, now: Instant) -> bool {
        let Some(e) = self.entry_mut().filter(|e| e.busy.is_none()) else { return false };
        e.busy = Some(Busy { id: id.into(), since: now, card: false });
        e.trouble.take_if(|t| !matches!(t, Trouble::Failed(..)));
        true
    }

    /// A control is set, which shows at once. False if it cannot be set to that.
    pub fn set(&mut self, id: &str, to: Value, now: Instant) -> bool {
        let Some(e) = self.entry_mut().filter(|e| e.control(id).is_some_and(|c| c.takes(&to))) else { return false };
        e.set.retain(|s| s.0 != id);
        e.set.push((id.into(), to));
        // Another one may be set before the first is done.
        e.busy = Some(Busy { id: id.into(), since: now, card: false });
        e.trouble.take_if(|t| !matches!(t, Trouble::Failed(..)));
        true
    }

    /// Gives up on what had no answer for too long. True when there was any.
    pub fn give_up(&mut self, now: Instant) -> bool {
        let mut any = false;
        for e in &mut self.all {
            if e.busy.take_if(|b| now.saturating_duration_since(b.since) >= LATE).is_some() {
                e.set.clear();
                e.trouble.get_or_insert(Trouble::Silent);
                any = true;
            }
        }
        any
    }

    /// When something has to be looked at again, if ever.
    pub fn next(&self, now: Instant) -> Option<Duration> {
        self.all.iter().filter_map(|e| e.busy.as_ref()).map(|b| {
            let gone = now.saturating_duration_since(b.since);
            if gone < SOON { SOON - gone } else { LATE.saturating_sub(gone) }
        }).min()
    }

    /// What was refused is old news once the page was closed.
    pub fn forget(&mut self) {
        for e in &mut self.all {
            e.trouble.take_if(|t| !matches!(t, Trouble::Failed(..)));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::sources::plugins::controls;
    use serde_json::json;

    pub fn on(id: &str) -> On {
        On { id: id.into(), name: format!("The {id}"), logo: None, stays: false }
    }

    pub fn card(title: &str) -> Card {
        Card { title: title.into(), ..Default::default() }
    }

    fn deck(ids: &[&str]) -> Deck {
        let mut d = Deck::default();
        assert!(d.list(ids.iter().map(|id| on(id)).collect()));
        d
    }

    fn shows(d: &mut Deck, id: &str, card: Card) -> bool {
        d.news(id, What::Card(Box::new(card)), false, 7)
    }

    fn failed(on: bool) -> What {
        What::Failed("why".into(), on)
    }

    #[test]
    fn all_that_are_on_are_there_also_with_nothing_to_show() {
        let mut d = deck(&["a", "b"]);
        assert!(!d.entry().unwrap().heard && d.entry().unwrap().card.is_none());
        assert!(d.news("a", What::Nothing, false, 1));
        assert!(!d.news("a", What::Nothing, false, 2), "the same again is no news");
        assert!(d.entry().unwrap().heard && d.all.len() == 2);
        assert!(!d.news("nobody", What::Nothing, false, 1));
        // Switched off, it is gone at once, and the others keep what they show.
        assert!(shows(&mut d, "b", card("B")));
        assert!(!d.list(vec![on("a"), on("b")]) && d.list(vec![on("b")]));
        assert_eq!(d.entry().unwrap().card, Some(card("B")));
        assert!(d.list(vec![]) && d.entry().is_none() && !d.turn(1));
    }

    #[test]
    fn it_stays_on_the_one_that_was_used_last() {
        let mut d = Deck::default();
        // From the settings, before any of them was started.
        d.show("b");
        d.list(vec![on("a")]);
        assert_eq!((d.entry().unwrap().is.id.as_str(), d.wanted()), ("a", "b"));
        d.list(vec![on("a"), on("b")]);
        assert_eq!(d.entry().unwrap().is.id, "b");
        // Another one that becomes active takes its place only on the closed island.
        shows(&mut d, "a", Card { live: true, ..card("A") });
        assert_eq!((d.entry().unwrap().is.id.as_str(), d.closed(&[]).unwrap().is.id.as_str()), ("b", "a"));
        assert!(!d.turn(1) && d.turn(-1) && !d.turn(-1));
        assert_eq!(d.wanted(), "a");
    }

    #[test]
    fn a_failing_one_keeps_its_card_and_says_why() {
        let mut d = deck(&["a"]);
        shows(&mut d, "a", Card { live: true, ..card("A") });
        for goes_on in [false, false, true, true] {
            d.news("a", failed(goes_on), false, 9);
            let e = d.entry().unwrap();
            assert_eq!((e.card.as_ref().unwrap().title.as_str(), e.at, e.old(), e.live()), ("A", 7, true, !goes_on));
        }
        assert!(!d.news("a", failed(true), false, 9));
        // The same card again, and all is well.
        assert!(shows(&mut d, "a", Card { live: true, ..card("A") }));
        assert!(!d.entry().unwrap().failed() && d.entry().unwrap().live());
    }

    #[test]
    fn a_click_is_at_work_until_its_answer() {
        let now = Instant::now();
        for answer in [What::Card(Box::new(card("A"))), What::Done(None), failed(false), What::Nothing] {
            let mut d = deck(&["a"]);
            shows(&mut d, "a", card("A"));
            assert!(d.use_it("go", now));
            assert!(!d.use_it("go", now) && !d.use_it("other", now), "a second click");
            assert_eq!((d.entry().unwrap().works(now), d.next(now)), (None, Some(SOON)));
            assert_eq!(d.entry().unwrap().works(now + SOON), Some("go"));
            // A card that was on its way before is no answer.
            shows(&mut d, "a", card("Other"));
            assert_eq!(d.entry().unwrap().works(now + SOON), Some("go"));
            assert!(d.news("a", answer, true, 8));
            assert_eq!((d.entry().unwrap().works(now + SOON), d.next(now)), (None, None));
        }
    }

    #[test]
    fn nothing_is_waited_for_forever() {
        let now = Instant::now();
        let mut d = deck(&["a"]);
        shows(&mut d, "a", card("A"));
        d.use_it("go", now);
        assert!(!d.give_up(now + LIMIT) && d.next(now + LIMIT) == Some(LATE - LIMIT));
        assert!(d.give_up(now + LATE) && !d.give_up(now + LATE));
        assert_eq!(d.entry().unwrap().trouble, Some(Trouble::Silent));
        assert!(!d.entry().unwrap().old(), "what it shows is still true");
        // The next click takes the message away.
        assert!(d.use_it("go", now + LATE) && !d.entry().unwrap().failed());
    }

    #[test]
    fn only_three_are_pinned_and_the_first_gives_way() {
        let all = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let on = |_: &str| true;
        assert_eq!(pinned(&[], "a", on), all(&["a"]));
        assert_eq!(pinned(&all(&["a", "b"]), "a", on), all(&["b"]));
        assert_eq!(pinned(&all(&["a", "b", "c"]), "d", on), all(&["b", "c", "d"]));
        // One that is switched off takes no room, and is there again once it is on.
        assert_eq!(pinned(&all(&["off", "b", "c"]), "d", |id| id != "off"), all(&["off", "b", "c", "d"]));
        assert_eq!(pinned(&all(&["off", "b", "c", "d"]), "e", |id| id != "off"), all(&["off", "c", "d", "e"]));
    }

    #[test]
    fn one_on_the_bar_needs_no_bubble() {
        let mut d = deck(&["a", "b"]);
        for id in ["a", "b"] {
            shows(&mut d, id, Card { live: true, ..card(id) });
        }
        let closed = |d: &Deck, bar: &[&str]| d.closed(&bar.iter().map(|b| b.to_string()).collect::<Vec<_>>()).map(|e| e.is.id.clone());
        assert_eq!(closed(&d, &[]).as_deref(), Some("a"));
        assert_eq!(closed(&d, &["a"]).as_deref(), Some("b"));
        assert_eq!(closed(&d, &["a", "b"]), None);
    }

    #[test]
    fn a_new_card_before_the_answer_counts() {
        let now = Instant::now();
        let with = |at: u32| Card { controls: controls::read(&json!({ "controls": [{ "id": "n", "type": "number", "value": at }] })), ..card("A") };
        let mut d = deck(&["a"]);
        shows(&mut d, "a", with(10));
        d.set("n", json!(40), now);
        // It took another value than it was given, and says so before it answers.
        d.news("a", What::Card(Box::new(with(30))), false, 8);
        d.news("a", What::Done(None), true, 8);
        assert_eq!(d.entry().unwrap().value("n", &json!(30)), &json!(30));
    }

    #[test]
    fn a_control_moves_at_once_and_goes_back_if_refused() {
        let now = Instant::now();
        let with = |at: u32| Card { controls: controls::read(&json!({ "controls": [{ "id": "n", "type": "number", "value": at }] })), ..card("A") };
        let mut d = deck(&["a"]);
        shows(&mut d, "a", with(10));
        let value = |d: &Deck| d.entry().unwrap().value("n", &json!(10)).clone();
        assert!(!d.set("n", json!(101), now) && !d.set("other", json!(1), now));
        assert!(d.set("n", json!(40), now) && d.set("n", json!(50), now));
        assert_eq!(value(&d), json!(50));
        // An older card does not make it jump back.
        shows(&mut d, "a", with(10));
        assert_eq!(value(&d), json!(50));
        d.news("a", What::Done(Some("Not on battery".into())), true, 8);
        assert_eq!((value(&d), &d.entry().unwrap().trouble), (json!(10), &Some(Trouble::Refused("Not on battery".into()))));
        d.forget();
        assert!(!d.entry().unwrap().failed());
        // Done, it is what the plugin says from then on.
        d.set("n", json!(60), now);
        d.news("a", What::Done(None), true, 8);
        assert_eq!(value(&d), json!(60));
        shows(&mut d, "a", with(60));
        assert!(d.entry().unwrap().set.is_empty());
    }
}
