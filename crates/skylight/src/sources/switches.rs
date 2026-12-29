//! What the special keys of a keyboard change: Caps Lock and the like, the
//! volume, the microphone, the brightness of the screen, and the language that
//! is typed in. This only asks how they are now, never what is typed.

#[cfg_attr(windows, path = "../windows/sources/switches.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/switches.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/switches.rs")]
mod os;
#[cfg(windows)]
pub use os::lit;
pub use os::asks;

/// What is printed on the keys, which is the same in every language.
const LOCKS: [&str; 3] = ["Caps Lock", "Num Lock", "Scroll Lock"];

/// Which of them the user wants to hear of.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Want {
    pub locks: bool,
    pub mic: bool,
    pub language: bool,
    pub levels: bool,
}

/// Something, and the device or window it is about. Another device has another
/// volume, which nobody changed.
type Of<T> = Option<(u64, T)>;

#[derive(Clone, Debug, Default, PartialEq)]
struct Reading {
    /// In the order of their names.
    locks: Option<[bool; 3]>,
    /// Whether it is muted.
    mic: Of<bool>,
    /// In percent, and whether it is muted.
    sound: Of<(u8, bool)>,
    light: Option<u8>,
    /// The language, and the layout if there are several for it.
    language: Of<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The key, and whether it is on.
    Lock(&'static str, bool),
    /// Whether it is muted.
    Mic(bool),
    Sound(u8, bool),
    Light(u8),
    Language(String, String),
}

/// Tells what is news from one look to the next.
#[derive(Default)]
pub struct Switches {
    watch: os::Watch,
    last: Reading,
    /// The language as last seen, which counts once it is seen twice. A window
    /// that comes to the front takes a moment to follow the others.
    seen: Of<(String, String)>,
}

impl Switches {
    pub fn look(&mut self, want: Want) -> Option<Change> {
        let now = self.watch.read(want);
        self.compare(now)
    }

    fn compare(&mut self, mut now: Reading) -> Option<Change> {
        fn news<T: PartialEq + Clone>(last: &Of<T>, now: &Of<T>) -> Option<T> {
            let ((a, old), (b, new)) = (last.as_ref()?, now.as_ref()?);
            (a == b && old != new).then(|| new.clone())
        }
        let settled = now.language == self.seen;
        self.seen = now.language.take();
        now.language = if settled && self.seen.is_some() { self.seen.clone() } else { self.last.language.clone() };
        let last = std::mem::replace(&mut self.last, now);
        let now = &self.last;
        let lock = last.locks.zip(now.locks).and_then(|(a, b)| (0..b.len()).find(|i| a[*i] != b[*i]).map(|i| Change::Lock(LOCKS[i], b[i])));
        lock.or_else(|| news(&last.mic, &now.mic).map(Change::Mic))
            .or_else(|| news(&last.sound, &now.sound).map(|(level, muted)| Change::Sound(level, muted)))
            .or_else(|| news(&last.language, &now.language).map(|(name, layout)| Change::Language(name, layout)))
            .or_else(|| last.light.zip(now.light).filter(|(a, b)| a != b).map(|(_, b)| Change::Light(b)))
    }

    /// What changes until the next look is no news.
    pub fn forget(&mut self) {
        self.last = Reading::default();
        self.seen = None;
    }
}

/// A part of 1 in percent.
fn percent(part: f32) -> u8 {
    (part.clamp(0.0, 1.0) * 100.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_of_a_lock_is_news() {
        let mut s = Switches::default();
        let mut look = |locks| s.compare(Reading { locks: Some(locks), ..Default::default() });
        // Num Lock is on from the start, which nobody has to be told.
        assert_eq!(look([false, true, false]), None);
        assert_eq!(look([false, true, false]), None);
        assert_eq!(look([true, true, false]), Some(Change::Lock("Caps Lock", true)));
        assert_eq!(look([true, true, false]), None);
        assert_eq!(look([false, true, false]), Some(Change::Lock("Caps Lock", false)));
        assert_eq!(look([false, false, false]), Some(Change::Lock("Num Lock", false)));
        assert_eq!(look([false, false, true]), Some(Change::Lock("Scroll Lock", true)));
        // Switched while the computer was locked.
        s.forget();
        assert_eq!(s.compare(Reading { locks: Some([true; 3]), ..Default::default() }), None);
    }

    #[test]
    fn another_device_is_not_another_volume() {
        let mut s = Switches::default();
        let mut look = |device, level, muted| s.compare(Reading { sound: Some((device, (level, muted))), ..Default::default() });
        assert_eq!(look(1, 40, false), None);
        assert_eq!(look(1, 42, false), Some(Change::Sound(42, false)));
        assert_eq!(look(1, 42, true), Some(Change::Sound(42, true)));
        // Headphones.
        assert_eq!(look(2, 80, false), None);
        assert_eq!(look(2, 78, false), Some(Change::Sound(78, false)));
        // Switched off in the settings, and on again.
        assert_eq!(s.compare(Reading::default()), None);
        assert_eq!(s.compare(Reading { sound: Some((2, (10, false))), ..Default::default() }), None);
    }

    #[test]
    fn the_microphone_and_the_screen_tell_too() {
        let mut s = Switches::default();
        let mut look = |muted, light| s.compare(Reading { mic: Some((7, muted)), light, ..Default::default() });
        assert_eq!(look(false, None), None);
        assert_eq!(look(true, Some(50)), Some(Change::Mic(true)));
        assert_eq!(look(true, Some(60)), Some(Change::Light(60)));
        assert_eq!(look(false, Some(60)), Some(Change::Mic(false)));
    }

    #[test]
    fn a_language_counts_once_it_stays() {
        let mut s = Switches::default();
        let mut look = |of: u64, name: &str| s.compare(Reading { language: Some((of, (name.into(), String::new()))), ..Default::default() });
        assert_eq!((look(0, "English"), look(0, "English")), (None, None));
        assert_eq!(look(0, "Khmer"), None);
        assert_eq!(look(0, "Khmer"), Some(Change::Language("Khmer".into(), String::new())));
        assert_eq!(look(0, "Khmer"), None);
        // A window that is late to follow.
        assert_eq!((look(0, "English"), look(0, "Khmer"), look(0, "Khmer")), (None, None, None));
        // With a language for each window, going to another one is no change.
        assert_eq!((look(9, "English"), look(9, "English")), (None, None));
        // Nothing to ask for a moment.
        assert_eq!(s.compare(Reading::default()), None);
        let same = Reading { language: Some((9, ("English".into(), String::new()))), ..Default::default() };
        assert_eq!((s.compare(same.clone()), s.compare(same)), (None, None));
    }
}
