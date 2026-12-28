//! Caps Lock and the keys like it. This only asks which of them are on, never
//! what is typed.

#[cfg_attr(windows, path = "../windows/sources/locks.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/locks.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/locks.rs")]
mod os;
pub use os::read;

/// What is printed on the keys, which is the same in every language.
const NAMES: [&str; 3] = ["Caps Lock", "Num Lock", "Scroll Lock"];

/// Which of them are on, in the order of their names.
pub type Lit = [bool; 3];

/// Tells what is news from one look to the next.
#[derive(Default)]
pub struct Locks {
    last: Option<Lit>,
}

impl Locks {
    /// The key that was switched, and whether it is on now.
    pub fn look(&mut self, now: Lit) -> Option<(&'static str, bool)> {
        let last = self.last.replace(now)?;
        (0..now.len()).find(|i| now[*i] != last[*i]).map(|i| (NAMES[i], now[i]))
    }

    /// What changes until the next look is no news.
    pub fn forget(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_is_news() {
        let mut l = Locks::default();
        // Num Lock is on from the start, which nobody has to be told.
        assert_eq!(l.look([false, true, false]), None);
        assert_eq!(l.look([false, true, false]), None);
        assert_eq!(l.look([true, true, false]), Some(("Caps Lock", true)));
        assert_eq!(l.look([true, true, false]), None);
        assert_eq!(l.look([false, true, false]), Some(("Caps Lock", false)));
        assert_eq!(l.look([false, false, false]), Some(("Num Lock", false)));
        assert_eq!(l.look([false, false, true]), Some(("Scroll Lock", true)));
        // Switched while the computer was locked.
        l.forget();
        assert_eq!(l.look([true, true, true]), None);
    }
}
