//! What was copied lately, without any drawing. In memory only.

use crate::sources::clips::{Clip, What};

/// How many are kept, and how much memory they may take together.
const MOST: usize = 50;
const BYTES: usize = 32 * 1024 * 1024;
/// The same for those that are pinned, which always leaves room for others.
const PINS: usize = 20;
const PINNED: usize = 16 * 1024 * 1024;
/// How far into a long text is searched, in bytes.
const DEEP: usize = 64 * 1024;

pub struct Entry {
    /// Stays the same while others come and go.
    pub id: u64,
    pub clip: Clip,
    pub pinned: bool,
}

/// The pinned ones first, then the others, each with the latest on top.
#[derive(Default)]
pub struct History {
    entries: Vec<Entry>,
    last: u64,
}

impl History {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Where those that are not pinned start.
    fn pins(&self) -> usize {
        self.entries.iter().take_while(|e| e.pinned).count()
    }

    fn insert(&mut self, at: usize, clip: Clip, pinned: bool) -> u64 {
        self.last += 1;
        self.entries.insert(at, Entry { id: self.last, clip, pinned });
        self.last
    }

    /// Takes something that was copied, and says which one it is. What was there
    /// already comes to the top, and what is pinned stays where it is.
    pub fn add(&mut self, clip: Clip) -> u64 {
        let id = match self.entries.iter().position(|e| e.clip.what == clip.what) {
            Some(at) if self.entries[at].pinned => self.entries[at].id,
            Some(at) => {
                let entry = self.entries.remove(at);
                let id = entry.id;
                let top = self.pins();
                self.entries.insert(top, entry);
                id
            }
            None => self.insert(self.pins(), clip, false),
        };
        self.trim();
        id
    }

    /// Lets go of the oldest until the rest is within the limits.
    fn trim(&mut self) {
        let pins = self.pins();
        self.entries.truncate(pins + MOST);
        let mut bytes: usize = self.entries.iter().map(|e| e.clip.bytes()).sum();
        while bytes > BYTES && self.entries.len() > pins {
            bytes -= self.entries.pop().map_or(0, |e| e.clip.bytes());
        }
    }

    fn room(&self, clip: &Clip) -> bool {
        let pinned = self.entries.iter().filter(|e| e.pinned);
        self.pins() < PINS && pinned.map(|e| e.clip.bytes()).sum::<usize>() + clip.bytes() <= PINNED
    }

    /// Pins one, or no longer. False when there is no room for another.
    pub fn pin(&mut self, id: u64) -> bool {
        let Some(at) = self.entries.iter().position(|e| e.id == id) else { return true };
        if !self.entries[at].pinned && !self.room(&self.entries[at].clip) {
            return false;
        }
        let mut entry = self.entries.remove(at);
        entry.pinned ^= true;
        let to = if entry.pinned { 0 } else { self.pins() };
        self.entries.insert(to, entry);
        self.trim();
        true
    }

    /// Brings back those that were saved, in their order, below any pinned
    /// since.
    pub fn restore(&mut self, saved: Vec<Clip>) {
        for clip in saved {
            if let Some(at) = self.entries.iter().position(|e| e.clip.what == clip.what) {
                if self.entries[at].pinned {
                    continue;
                }
                self.entries.remove(at);
            }
            if self.room(&clip) {
                self.insert(self.pins(), clip, true);
            }
        }
        self.trim();
    }

    pub fn remove(&mut self, id: u64) {
        self.entries.retain(|e| e.id != id);
    }

    pub fn clear(&mut self) {
        // Hands the memory back as well.
        self.entries = vec![];
    }

    /// What is pinned, from the top.
    pub fn pinned(&self) -> Vec<What> {
        self.entries.iter().filter(|e| e.pinned).map(|e| e.clip.what.clone()).collect()
    }

    /// Those in which every word is found. `picture` is what pictures are called.
    pub fn find(&self, typed: &str, picture: &str) -> Vec<u64> {
        let typed = typed.to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        let fits = |e: &&Entry| {
            if words.is_empty() {
                return true;
            }
            let text = match &e.clip.what {
                What::Text(text) => start(text, DEEP).to_lowercase(),
                What::Picture(_) => picture.to_lowercase(),
            };
            words.iter().all(|w| text.contains(w))
        };
        self.entries.iter().filter(fits).map(|e| e.id).collect()
    }
}

/// The start of a text, at most `most` bytes of it.
fn start(text: &str, most: usize) -> &str {
    let mut end = text.len().min(most);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A text on one line, no longer than can be seen.
pub fn line(text: &str) -> String {
    let words: Vec<&str> = start(text, 2000).split_whitespace().collect();
    words.join(" ").chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn clip(text: &str) -> Clip {
        Clip { what: What::Text(text.into()), size: (0, 0), thumb: None }
    }

    /// A picture that takes this much.
    fn heavy(mark: u8, bytes: usize) -> Clip {
        Clip { what: What::Picture(Arc::from(vec![mark; bytes])), size: (1, 1), thumb: None }
    }

    fn with(texts: &[&str]) -> History {
        let mut h = History::default();
        texts.iter().for_each(|t| { h.add(clip(t)); });
        h
    }

    fn texts(h: &History) -> Vec<&str> {
        h.entries.iter().map(|e| match &e.clip.what { What::Text(t) => &**t, What::Picture(_) => "picture" }).collect()
    }

    fn id(h: &History, text: &str) -> u64 {
        h.entries[texts(h).iter().position(|t| *t == text).unwrap()].id
    }

    #[test]
    fn the_latest_is_on_top_and_nothing_is_there_twice() {
        let mut h = with(&["a", "b", "c"]);
        let a = id(&h, "a");
        assert_eq!(texts(&h), ["c", "b", "a"]);
        assert_eq!(h.add(clip("a")), a);
        assert_eq!(texts(&h), ["a", "c", "b"]);
    }

    #[test]
    fn pinned_ones_stay_on_top_and_in_place() {
        let mut h = with(&["a", "b", "c"]);
        let (a, b) = (id(&h, "a"), id(&h, "b"));
        assert!(h.pin(a) && h.pin(b));
        assert_eq!(texts(&h), ["b", "a", "c"]);
        h.add(clip("d"));
        assert_eq!(h.add(clip("a")), a);
        assert_eq!(texts(&h), ["b", "a", "d", "c"]);
        assert!(h.pin(b));
        assert_eq!(texts(&h), ["a", "b", "d", "c"]);
        assert_eq!(h.pinned(), [What::Text("a".into())]);
        h.remove(a);
        h.remove(99);
        assert_eq!(texts(&h), ["b", "d", "c"]);
        h.clear();
        assert!(h.entries().is_empty() && h.pin(b));
    }

    #[test]
    fn there_is_a_limit_in_number_that_spares_the_pinned() {
        let mut h = with(&["first"]);
        assert!(h.pin(id(&h, "first")));
        (0..MOST * 2).for_each(|n| { h.add(clip(&n.to_string())); });
        assert_eq!(h.entries().len(), MOST + 1);
        assert_eq!((texts(&h)[0], texts(&h)[1]), ("first", "99"));
        for e in h.entries.iter().skip(1).take(PINS).map(|e| e.id).collect::<Vec<_>>() {
            h.pin(e);
        }
        assert_eq!(h.pins(), PINS);
    }

    #[test]
    fn there_is_a_limit_in_size() {
        let mut h = History::default();
        let part = 10 * 1024 * 1024;
        let first = h.add(heavy(1, part));
        assert!(h.pin(first));
        // Another as large does not fit beside it, but can still be copied.
        let second = h.add(heavy(2, part));
        assert!(!h.pin(second));
        (3..9).for_each(|n| { h.add(heavy(n, part)); });
        assert!(h.entries.iter().map(|e| e.clip.bytes()).sum::<usize>() <= BYTES);
        assert!(h.get(first).is_some() && h.get(second).is_none());
        assert_eq!(h.entries()[1].clip, heavy(8, part));
    }

    #[test]
    fn saved_ones_come_back_below_newer_ones() {
        let mut h = with(&["x", "b", "new"]);
        assert!(h.pin(id(&h, "new")));
        h.restore(vec![clip("a"), clip("b"), clip("new")]);
        assert_eq!(texts(&h), ["new", "a", "b", "x"]);
        assert_eq!(h.pins(), 3);
    }

    #[test]
    fn every_word_has_to_be_found() {
        let mut h = with(&["Send the Report", "https://example.com/report", "\u{1794}\u{17b6}\u{1791}"]);
        let photo = h.add(heavy(1, 10));
        let found = |typed: &str| h.find(typed, "Picture");
        assert_eq!(found("REPORT").len(), 2);
        assert_eq!(found("report send"), [id(&h, "Send the Report")]);
        assert_eq!(found("\u{17b6}").len(), 1);
        assert_eq!(found("pict"), [photo]);
        assert_eq!((found("  ").len(), found("nothing").len()), (4, 0));
    }

    #[test]
    fn a_line_has_no_breaks_and_an_end() {
        assert_eq!(line("  one\r\n\ttwo  "), "one two");
        assert_eq!(line(&"\u{1794}".repeat(5000)).chars().count(), 200);
        assert_eq!(start("\u{1794}a", 2), "");
    }
}
