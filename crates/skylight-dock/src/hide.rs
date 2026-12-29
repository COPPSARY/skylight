//! When the dock is out of the way. It goes by the same rules as the island.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hide {
    #[default]
    Never,
    /// While a window is where it would be.
    Apps,
    /// Until it is called.
    Always,
}

impl Hide {
    pub fn read(text: &str) -> Option<Self> {
        Some(match text {
            "never" => Self::Never,
            "apps" => Self::Apps,
            "always" => Self::Always,
            _ => return None,
        })
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Apps => "apps",
            Self::Always => "always",
        }
    }
}

/// Whether it has to make way, and whether it was called all the same.
#[derive(Default)]
pub struct Place {
    tucked: bool,
    peek: bool,
}

impl Place {
    /// True if that is new.
    pub fn tuck(&mut self, on: bool) -> bool {
        self.peek &= on;
        std::mem::replace(&mut self.tucked, on) != on
    }

    pub fn away(&self) -> bool {
        self.tucked && !self.peek
    }

    pub fn peek(&mut self, on: bool) {
        self.peek = on && self.tucked;
    }

    pub fn peeking(&self) -> bool {
        self.peek
    }
}

/// Tells a pointer that waits on the edge of the screen from one that is on its way
/// to something there.
#[derive(Default)]
pub struct Edge {
    looks: u32,
    clicked: bool,
}

impl Edge {
    /// Looked at a few times a second. True once, when the dock is wanted.
    pub fn look(&mut self, on: bool, pressed: bool) -> bool {
        if !on {
            *self = Self::default();
            return false;
        }
        self.clicked |= pressed;
        self.looks += 1;
        self.looks == 3 && !self.clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_makes_way_and_comes_when_called() {
        let mut p = Place::default();
        p.peek(true);
        assert!(!p.away() && !p.peeking(), "nothing to come back from");
        assert!(p.tuck(true) && !p.tuck(true) && p.away());
        p.peek(true);
        assert!(!p.away() && p.peeking() && !p.tuck(true), "stays while it is still in the way");
        p.peek(false);
        assert!(p.away());
        p.peek(true);
        assert!(p.tuck(false) && !p.away() && !p.peeking());
        assert!(p.tuck(true) && p.away(), "an old call does not count again");
    }

    #[test]
    fn only_waiting_on_the_edge_calls_it() {
        let mut e = Edge::default();
        let mut go = |all: &[(bool, bool)]| all.iter().filter(|(on, pressed)| e.look(*on, *pressed)).count();
        assert_eq!(go(&[(true, false); 2]), 0);
        assert_eq!(go(&[(false, false), (true, false), (true, false)]), 0);
        assert_eq!(go(&[(true, false); 9]), 1, "once, however long it stays");
        assert_eq!(go(&[(false, false), (true, false), (true, true), (true, false), (true, false)]), 0);
    }

    #[test]
    fn choices_have_names() {
        for h in [Hide::Never, Hide::Apps, Hide::Always] {
            assert_eq!(Hide::read(h.text()), Some(h));
        }
        assert_eq!(Hide::read("sometimes"), None);
    }
}
