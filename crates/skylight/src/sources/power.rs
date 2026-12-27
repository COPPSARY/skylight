//! Charger, battery and power mode. The system says when something changes,
//! so nothing here looks on its own.

use std::time::{Duration, Instant};

#[cfg_attr(windows, path = "../windows/sources/power.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/power.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/power.rs")]
mod os;
#[cfg(windows)]
pub use os::dark;
pub use os::{read, start};

/// Plugging in may switch the power mode as well, which is one event, not two.
pub const TOGETHER: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// With the battery level in percent.
    Plugged(u8),
    Unplugged(u8),
    Low(u8),
    Saver(bool),
    Mode(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    plugged: bool,
    percent: u8,
    saver: bool,
}

impl Reading {
    /// Whether to do without what only looks nice.
    pub fn thrifty(self) -> bool {
        self.saver && !self.plugged
    }

    /// Battery level in percent, and whether it is plugged in.
    pub fn level(self) -> (u8, bool) {
        (self.percent, self.plugged)
    }
}

/// Tells what is news from one reading to the next.
#[derive(Default)]
pub struct Power {
    last: Option<Reading>,
    /// Level of the last warning, so one level warns once.
    warned: Option<u8>,
    mode: Option<&'static str>,
    moved: Option<Instant>,
}

impl Power {
    /// `low` is the level to warn at. It warns again at 10 and 5 percent.
    pub fn look(&mut self, now: Reading, low: u32, at: Instant) -> Option<Change> {
        let last = self.last.replace(now)?;
        if now.plugged {
            self.warned = None;
        }
        if now.plugged != last.plugged {
            self.moved = Some(at);
            return Some(if now.plugged { Change::Plugged(now.percent) } else { Change::Unplugged(now.percent) });
        }
        // The deepest level reached, so waking up nearly empty warns once.
        let level = [5, 10, low as u8].into_iter().filter(|l| *l <= low as u8).find(|l| now.percent <= *l);
        if let Some(level) = level.filter(|l| !now.plugged && self.warned.is_none_or(|w| *l < w)) {
            self.warned = Some(level);
            // Battery saver often starts at the same moment.
            self.moved = Some(at);
            return Some(Change::Low(now.percent));
        }
        (now.saver != last.saver && !self.recent(at)).then(|| {
            self.moved = Some(at);
            Change::Saver(now.saver)
        })
    }

    pub fn mode(&mut self, mode: i32, at: Instant) -> Option<Change> {
        // Battery saver has its own message, and games switch by themselves.
        let name = match mode {
            1 => "Best efficiency",
            2 => "Balanced",
            3 => "Better performance",
            4 => "Best performance",
            _ => return None,
        };
        let last = self.mode.replace(name)?;
        (last != name && !self.recent(at)).then_some(Change::Mode(name))
    }

    /// Somebody else already told of a change, which may move the power mode too.
    pub fn told(&mut self, at: Instant) {
        self.moved = Some(at);
    }

    fn recent(&self, at: Instant) -> bool {
        self.moved.is_some_and(|t| at.duration_since(t) < TOGETHER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(percent: u8, plugged: bool, saver: bool) -> Reading {
        Reading { plugged, percent, saver }
    }

    #[test]
    fn the_first_reading_is_not_news() {
        let (mut p, now) = (Power::default(), Instant::now());
        assert_eq!(p.look(at(8, false, true), 20, now), None);
        assert_eq!((p.mode(2, now), p.mode(2, now)), (None, None));
    }

    #[test]
    fn battery_saver_matters_only_on_battery() {
        assert!(at(50, false, true).thrifty());
        assert!(!at(50, true, true).thrifty());
        assert!(!at(50, false, false).thrifty());
    }

    #[test]
    fn the_charger_comes_and_goes() {
        let (mut p, now) = (Power::default(), Instant::now());
        p.look(at(50, false, false), 20, now);
        assert_eq!(p.look(at(50, true, false), 20, now), Some(Change::Plugged(50)));
        assert_eq!(p.look(at(51, true, false), 20, now), None);
        assert_eq!(p.look(at(51, false, false), 20, now), Some(Change::Unplugged(51)));
    }

    #[test]
    fn low_battery_warns_once_at_each_level() {
        let (mut p, now) = (Power::default(), Instant::now());
        let mut look = |percent, plugged| p.look(at(percent, plugged, false), 20, now);
        look(22, false);
        let seen: Vec<_> = [21, 20, 19, 20, 11, 10, 9, 5, 4].into_iter().filter_map(|n| look(n, false)).collect();
        assert_eq!(seen, [Change::Low(20), Change::Low(10), Change::Low(5)]);
        // Charging starts over, and nothing warns while it charges.
        look(5, true);
        assert_eq!(look(6, true), None);
        look(6, false);
        assert_eq!(look(6, false), Some(Change::Low(6)));
    }

    #[test]
    fn one_action_is_one_message() {
        let (mut p, now) = (Power::default(), Instant::now());
        p.look(at(60, false, true), 20, now);
        p.mode(1, now);
        p.look(at(60, true, true), 20, now);
        assert_eq!((p.look(at(60, true, false), 20, now), p.mode(4, now)), (None, None));
        let later = now + TOGETHER;
        assert_eq!(p.look(at(60, true, true), 20, later), Some(Change::Saver(true)));
        assert_eq!(p.mode(2, later + TOGETHER), Some(Change::Mode("Balanced")));
        // An app told of it first, and then not again.
        p.told(later + TOGETHER * 3);
        assert_eq!(p.mode(4, later + TOGETHER * 3), None);
        assert_eq!(p.mode(2, later + TOGETHER * 5), Some(Change::Mode("Balanced")));
        // A game starts and ends.
        assert_eq!((p.mode(5, later + TOGETHER), p.mode(2, later + TOGETHER)), (None, None));
    }
}
