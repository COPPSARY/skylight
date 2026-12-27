//! When a task is due, and when it comes back. Kept as the clock on the wall
//! shows it, so nine o'clock stays nine o'clock when the clocks change.

use super::clock;
use crate::i18n::tr;

const DAY: i64 = 24 * 60;

/// Minutes on the clock on the wall, from the first one of 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp(pub i64);

/// Days since the first one of 1970, in the calendar used now.
pub fn days(year: i32, month: u32, day: u32) -> i64 {
    // Years that begin in March have their leap day at the end.
    let year = i64::from(year) - i64::from(month <= 2);
    let (era, of) = (year.div_euclid(400), year.rem_euclid(400));
    let day_of = (153 * ((i64::from(month) + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + of * 365 + of / 4 - of / 100 + day_of - 719_468
}

impl Stamp {
    /// The minute at these Unix seconds.
    pub fn at(unix: i64) -> Self {
        Self::read(&clock::stamp(unix)).unwrap_or(Self(unix.div_euclid(60)))
    }

    /// The Unix seconds when a clock here shows this.
    pub fn unix(self) -> i64 {
        // Starts as if this was Greenwich, and follows what the clock says there.
        (0..3).fold(self.0 * 60, |at, _| at + (self.0 - Self::at(at).0) * 60)
    }

    /// Reads a time such as 2026-12-31 09:05.
    pub fn read(text: &str) -> Option<Self> {
        let (date, time) = text.trim().split_once(' ')?;
        let mut date = date.split('-');
        let (year, month, day) = (date.next()?.parse().ok()?, date.next()?.parse().ok()?, date.next()?.parse().ok()?);
        let (hour, minute) = time.split_once(':')?;
        let (hour, minute): (i64, i64) = (hour.parse().ok()?, minute.parse().ok()?);
        let fits = (1..=9999).contains(&year) && (1..=12).contains(&month) && (0..24).contains(&hour) && (0..60).contains(&minute);
        let at = Self(days(year, month, day) * DAY + hour * 60 + minute);
        // A day that is not there, such as the 31st of June, comes out as another.
        (fits && date.next().is_none() && at.date() == (year, month, day)).then_some(at)
    }

    pub fn text(self) -> String {
        let (year, month, day) = self.date();
        format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", self.minute() / 60, self.minute() % 60)
    }

    /// Days since the first one of 1970.
    pub fn day(self) -> i64 {
        self.0.div_euclid(DAY)
    }

    /// Minutes since midnight.
    pub fn minute(self) -> i64 {
        self.0.rem_euclid(DAY)
    }

    pub fn on_day(self, day: i64) -> Self {
        Self(day * DAY + self.minute())
    }

    pub fn at_minute(self, minute: i64) -> Self {
        Self(self.day() * DAY + minute.rem_euclid(DAY))
    }

    /// From 0 for Sunday.
    pub fn weekday(self) -> usize {
        (self.day() + 4).rem_euclid(7) as usize
    }

    pub fn date(self) -> (i32, u32, u32) {
        let day = self.day() + 719_468;
        let (era, of) = (day.div_euclid(146_097), day.rem_euclid(146_097));
        let year = (of - of / 1460 + of / 36_524 - of / 146_096) / 365;
        let of = of - (365 * year + year / 4 - year / 100);
        let month = (5 * of + 2) / 153;
        let day = of - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        ((year + era * 400 + i64::from(month <= 2)) as i32, month as u32, day as u32)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Once,
    Daily,
    /// From Monday to Friday.
    Weekdays,
    Weekly,
}

impl Repeat {
    pub const ALL: [Self; 4] = [Self::Once, Self::Daily, Self::Weekdays, Self::Weekly];

    /// As it is in the file.
    pub fn word(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Daily => "daily",
            Self::Weekdays => "weekdays",
            Self::Weekly => "weekly",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.word() == word)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Once => tr("Never"),
            Self::Daily => tr("Every day"),
            Self::Weekdays => tr("On weekdays"),
            Self::Weekly => tr("Every week"),
        }
    }

    /// The time after `at` when it comes back. Never for something done once.
    fn after(self, at: Stamp) -> Option<Stamp> {
        let on = |days| Stamp(at.0 + days * DAY);
        match self {
            Self::Once => None,
            Self::Daily => Some(on(1)),
            Self::Weekdays => Some(on(match at.weekday() { 5 => 3, 6 => 2, _ => 1 })),
            Self::Weekly => Some(on(7)),
        }
    }

    /// The first time from `at` on that is later than `now`. Something done once
    /// keeps its time.
    pub fn settle(self, mut at: Stamp, now: Stamp) -> Stamp {
        if self == Self::Weekdays && matches!(at.weekday(), 0 | 6) {
            at = self.after(at).unwrap_or(at);
        }
        while at <= now {
            let Some(next) = self.after(at) else { break };
            at = next;
        }
        at
    }

    /// Whether something that is due on `from` is there on `day` too.
    pub fn falls(self, from: i64, day: i64) -> bool {
        match self {
            _ if day < from => false,
            Self::Once => day == from,
            Self::Daily => true,
            Self::Weekdays => day == from || !matches!(Stamp(day * DAY).weekday(), 0 | 6),
            Self::Weekly => (day - from) % 7 == 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Due {
    pub at: Stamp,
    /// The island said so already.
    pub told: bool,
    /// When to say it again, after "Later".
    pub again: Option<Stamp>,
}

impl Due {
    pub fn new(at: Stamp) -> Self {
        Self { at, told: false, again: None }
    }

    /// When the island has something to say next.
    pub fn next(&self) -> Option<Stamp> {
        let first = (!self.told).then_some(self.at);
        first.into_iter().chain(self.again).min()
    }

    /// Whether it is time to say it. Then it counts as said, once for all the
    /// times that were missed.
    pub fn ring(&mut self, repeat: Repeat, now: Stamp) -> bool {
        if self.next().is_none_or(|at| at > now) {
            return false;
        }
        self.again = None;
        if !self.told && self.at <= now {
            // The last time it should have been said.
            while let Some(next) = repeat.after(self.at).filter(|next| *next <= now) {
                self.at = next;
            }
            match repeat.after(self.at) {
                // Of a day that is over, so today's is still to come.
                Some(next) if self.at.day() < now.day() => self.at = next,
                _ => self.told = true,
            }
        }
        true
    }

    /// A new day began. What came yesterday and is over moves on.
    pub fn roll(&mut self, repeat: Repeat, done: bool, today: i64) {
        if done {
            self.again = None;
        }
        if !(self.told || done) {
            return;
        }
        while self.at.day() < today {
            let Some(next) = repeat.after(self.at) else { return };
            (self.at, self.told) = (next, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Stamp {
        Stamp::read(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn times_read_back_as_written() {
        for text in ["2026-12-26 09:05", "2024-02-29 23:59", "1970-01-01 00:00", "1969-12-31 23:59", "2000-03-01 12:00", "9999-12-31 00:00"] {
            assert_eq!(at(text).text(), text);
        }
        assert_eq!(at("1970-01-01 00:00"), Stamp(0));
        assert_eq!((at("2026-12-26 09:00").weekday(), at("2026-12-27 09:00").weekday()), (6, 0));
        for odd in ["", "2026-12-26", "2026-02-29 09:00", "2026-06-31 09:00", "2026-13-01 09:00", "2026-12-26 24:00", "2026-12-26 09:60", "2026-1-1-1 09:00", "x y"] {
            assert_eq!(Stamp::read(odd), None, "{odd}");
        }
        for day in -800_000..800_000 {
            let (y, m, d) = Stamp(day * DAY).date();
            assert_eq!(days(y, m, d), day);
        }
    }

    #[test]
    fn the_clock_here_goes_both_ways() {
        // No place changes its clocks at noon.
        for day in 0..800 {
            let noon = at("2026-01-01 12:00");
            let noon = noon.on_day(noon.day() + day);
            assert_eq!(Stamp::at(noon.unix()), noon);
        }
    }

    #[test]
    fn it_comes_back_when_it_should() {
        let friday = at("2026-12-25 09:00");
        let after = |r: Repeat| r.after(friday).map(Stamp::text);
        assert_eq!(after(Repeat::Once), None);
        assert_eq!(after(Repeat::Daily).unwrap(), "2026-12-26 09:00");
        assert_eq!(after(Repeat::Weekdays).unwrap(), "2026-12-28 09:00");
        assert_eq!(after(Repeat::Weekly).unwrap(), "2027-01-01 09:00");
        // Set for a Saturday, it begins on Monday.
        let saturday = at("2026-12-26 09:00");
        assert_eq!(Repeat::Weekdays.settle(saturday, friday).text(), "2026-12-28 09:00");
        assert_eq!(Repeat::Daily.settle(friday, at("2026-12-25 09:00")), saturday);
        assert_eq!(Repeat::Once.settle(friday, saturday), friday);
    }

    #[test]
    fn once_is_said_once() {
        let mut d = Due::new(at("2026-12-26 09:00"));
        assert!(!d.ring(Repeat::Once, at("2026-12-26 08:59")));
        // The computer was off for two days.
        assert!(d.ring(Repeat::Once, at("2026-12-28 10:00")));
        assert!(!d.ring(Repeat::Once, at("2026-12-28 10:00")));
        assert_eq!((d.next(), d.at), (None, at("2026-12-26 09:00")));
        d.roll(Repeat::Once, false, at("2026-12-29 00:00").day());
        assert_eq!(d.next(), None);
    }

    #[test]
    fn many_missed_days_are_said_once_and_today_still_comes() {
        // Woken before nine: yesterday's is said, and today's at nine.
        let mut d = Due::new(at("2026-12-21 09:00"));
        assert!(d.ring(Repeat::Daily, at("2026-12-26 08:00")));
        assert_eq!(d.next(), Some(at("2026-12-26 09:00")));
        assert!(!d.ring(Repeat::Daily, at("2026-12-26 08:00")));
        // Woken after nine: today's is said, and nothing more today.
        let mut d = Due::new(at("2026-12-21 09:00"));
        assert!(d.ring(Repeat::Daily, at("2026-12-26 10:00")));
        assert_eq!(d.next(), None);
        d.roll(Repeat::Daily, false, at("2026-12-27 00:00").day());
        assert_eq!(d.next(), Some(at("2026-12-27 09:00")));
    }

    #[test]
    fn later_says_it_again_without_moving_the_time() {
        let mut d = Due::new(at("2026-12-26 23:55"));
        assert!(d.ring(Repeat::Daily, at("2026-12-26 23:55")));
        d.again = Some(at("2026-12-27 00:05"));
        d.roll(Repeat::Daily, false, at("2026-12-27 00:00").day());
        assert_eq!((d.at, d.next()), (at("2026-12-27 23:55"), Some(at("2026-12-27 00:05"))));
        assert!(d.ring(Repeat::Daily, at("2026-12-27 00:05")));
        assert_eq!(d.next(), Some(at("2026-12-27 23:55")));
    }

    #[test]
    fn done_before_its_time_is_not_said() {
        let mut d = Due::new(at("2026-12-25 09:00"));
        d.roll(Repeat::Weekdays, true, at("2026-12-26 00:00").day());
        assert_eq!(d.next(), Some(at("2026-12-28 09:00")));
        // Missed and not done, it is still to be said.
        let mut d = Due::new(at("2026-12-25 09:00"));
        d.roll(Repeat::Weekdays, false, at("2026-12-26 00:00").day());
        assert_eq!(d.next(), Some(at("2026-12-25 09:00")));
    }

    #[test]
    fn days_with_a_reminder() {
        let friday = at("2026-12-25 09:00").day();
        let falls = |r: Repeat| (friday - 1..friday + 9).map(|d| if r.falls(friday, d) { 'x' } else { '.' }).collect::<String>();
        assert_eq!(falls(Repeat::Once), ".x........");
        assert_eq!(falls(Repeat::Daily), ".xxxxxxxxx");
        assert_eq!(falls(Repeat::Weekdays), ".x..xxxxx.");
        assert_eq!(falls(Repeat::Weekly), ".x......x.");
    }
}
