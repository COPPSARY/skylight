//! The page of the to-do card where a task gets its time: a day, an hour, a
//! minute, and how it comes back. Each line has two arrows, and can be scrolled.

use super::calendar::{DAYS, MONTHS};
use super::clock;
use super::due::{Repeat, Stamp};
use super::parts::{self, icon};
use crate::i18n::{self, fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::ui::Canvas;
use std::cell::Cell;
use windows::core::Result;

const PAD: f32 = 22.0;
const HEAD: f32 = 44.0;
const ROW: f32 = 34.0;
const ROWS: usize = 4;
const FOOT: f32 = HEAD + ROW * ROWS as f32 + 8.0;
const BUTTON: f32 = 34.0;
pub const TALL: f32 = FOOT + BUTTON + 16.0;
/// Between the two arrows of a line, on a usual card and on a narrow one.
const VALUE: f32 = 200.0;
const VALUE_NARROW: f32 = 170.0;
const NEAR: f32 = 16.0;
/// Where the time of a task for a later day begins.
const MORNING: i64 = 9 * 60;
/// An arrow moves the minutes on to the next five, scrolling by one.
const FIVE: i64 = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    Day,
    Hour,
    Minute,
    Repeat,
}

const LINES: [Line; ROWS] = [Line::Day, Line::Hour, Line::Minute, Line::Repeat];

#[derive(Debug, PartialEq)]
pub enum Press {
    /// An arrow in the middle of `at`, back or on.
    Step { at: (f32, f32), line: Line, on: bool },
    Save(Stamp, Repeat),
    Remove,
    Back,
}

pub struct Edit {
    /// The task it is for.
    pub id: u32,
    text: String,
    at: Stamp,
    repeat: Repeat,
    /// It has a time already, which can be taken away.
    had: bool,
    /// The line under the pointer when it was last scrolled.
    over: Cell<usize>,
}

/// Such as "December 31".
pub fn month_day(at: Stamp) -> String {
    let (_, month, day) = at.date();
    fill(tr("{month} {day}"), &[("month", &tr(MONTHS[month as usize - 1])), ("day", &day)])
}

/// Such as "Tomorrow" or "Fri December 31".
pub fn day_name(at: Stamp, now: Stamp) -> String {
    match at.day() - now.day() {
        0 => tr("Today").into(),
        1 => tr("Tomorrow").into(),
        _ => {
            let weekday = i18n::current().weekday(at.weekday()).unwrap_or(DAYS[at.weekday()]);
            format!("{weekday} {}", month_day(at))
        }
    }
}

/// Middle of the arrows of a line, back and on.
fn arrows(width: f32) -> [f32; 2] {
    let on = width - PAD - 10.0;
    [on - if width < 400.0 { VALUE_NARROW } else { VALUE }, on]
}

fn middle(line: usize) -> f32 {
    HEAD + (line as f32 + 0.5) * ROW
}

fn buttons(width: f32) -> [(f32, f32, f32, f32); 2] {
    let w = (width - PAD * 2.0 - 10.0) / 2.0;
    [(PAD, FOOT, w, BUTTON), (PAD + w + 10.0, FOOT, w, BUTTON)]
}

impl Edit {
    pub fn new(id: u32, text: &str, at: Option<Stamp>, repeat: Repeat, now: Stamp) -> Self {
        let had = at.is_some();
        // Otherwise the next full hour, which may be tomorrow's first.
        let next = Stamp((now.0.div_euclid(60) + 1) * 60);
        // One that is over is mostly opened to put it off.
        let at = match at {
            Some(at) if at > now => at,
            Some(at) if repeat != Repeat::Once => repeat.settle(at, now),
            _ => next,
        };
        Self { id, text: text.into(), at, repeat, had, over: Cell::new(0) }
    }

    /// For a task with a later day but no time: begins on that day.
    pub fn start_on(mut self, day: Option<i64>, now: Stamp) -> Self {
        if let Some(day) = day.filter(|day| *day > now.day()) {
            self.at = Stamp(MORNING).on_day(day);
        }
        self
    }

    /// The time to save, if there is one: something done once cannot be over.
    fn ready(&self, now: Stamp) -> Option<Stamp> {
        Some(self.repeat.settle(self.at, now)).filter(|at| *at > now)
    }

    fn change(&mut self, line: Line, by: i64, now: Stamp) {
        match line {
            Line::Day => self.at = self.at.on_day((self.at.day() + by).clamp(now.day(), now.day() + 3660)),
            Line::Hour => self.at = self.at.at_minute(self.at.minute() + by * 60),
            Line::Minute => {
                let (hour, minute) = (self.at.minute() / 60, self.at.minute() % 60);
                self.at = self.at.at_minute(hour * 60 + (minute + by).rem_euclid(60));
            }
            Line::Repeat => {
                let now = Repeat::ALL.iter().position(|r| *r == self.repeat).unwrap_or(0) as i64;
                self.repeat = Repeat::ALL[(now + by).rem_euclid(Repeat::ALL.len() as i64) as usize];
            }
        }
    }

    /// An arrow of a line was pressed.
    pub fn step(&mut self, line: Line, on: bool, now: Stamp) {
        let past = self.at.minute() % FIVE;
        let by = match (line, on) {
            (Line::Minute, true) => FIVE - past,
            (Line::Minute, false) => -if past == 0 { FIVE } else { past },
            (_, on) => if on { 1 } else { -1 },
        };
        self.change(line, by, now);
    }

    /// Whether there is a line at this height, to be scrolled.
    pub fn look(&self, y: f32) -> bool {
        let line = ((y - HEAD) / ROW).floor();
        let on = (0.0..ROWS as f32).contains(&line);
        if on {
            self.over.set(line as usize);
        }
        on
    }

    pub fn scroll(&mut self, steps: i32, now: Stamp) {
        self.change(LINES[self.over.get()], i64::from(steps), now);
    }

    pub fn press(&self, (x, y): (f32, f32), width: f32, now: Stamp) -> Option<Press> {
        if y < HEAD {
            return ((x - PAD - 5.0).abs() <= NEAR).then_some(Press::Back);
        }
        let on = |(l, t, w, h): (f32, f32, f32, f32)| (l..=l + w).contains(&x) && (t..=t + h).contains(&y);
        let [other, save] = buttons(width);
        if on(other) {
            return Some(if self.had { Press::Remove } else { Press::Back });
        }
        if on(save) {
            return self.ready(now).map(|at| Press::Save(at, self.repeat));
        }
        let line = LINES.iter().enumerate().find(|(i, _)| (y - middle(*i)).abs() <= NEAR)?;
        let arrow = arrows(width).into_iter().position(|a| (x - a).abs() <= NEAR)?;
        Some(Press::Step { at: (arrows(width)[arrow], middle(line.0)), line: *line.1, on: arrow == 1 })
    }

    pub fn draw(&self, c: &Canvas, width: f32, now: Stamp) -> Result<()> {
        icon(c, &icons::BACK, (PAD + 5.0, 24.0), 18.0, 0.7)?;
        parts::title(c, &self.text, (PAD + 22.0, 14.0, width - PAD * 2.0 - 22.0, 20.0))?;
        let unix = self.at.unix();
        for (i, line) in LINES.into_iter().enumerate() {
            let (name, value) = match line {
                Line::Day => (tr("Day"), day_name(self.at, now)),
                Line::Hour => (tr("Hour"), clock::moment(unix, unix)),
                Line::Minute => (tr("Minute"), format!("{:02}", self.at.minute() % 60)),
                Line::Repeat => (tr("Repeat"), self.repeat.name().to_string()),
            };
            let (y, [back, on]) = (middle(i), arrows(width));
            c.text.draw(c.dc, name, style(13.5, 500.0, Align::Left), (PAD, y - 10.0, back - NEAR - PAD, 20.0), &c.white(0.6)?)?;
            icon(c, &icons::BACK, (back, y), 16.0, 0.6)?;
            icon(c, &icons::MORE, (on, y), 16.0, 0.6)?;
            let area = (back + NEAR, y - 10.0, on - back - NEAR * 2.0, 20.0);
            let look = c.text.fit(&value, style(14.0, 600.0, Align::Center), area.2)?;
            c.text.draw(c.dc, &value, look, area, &c.white(0.95)?)?;
        }
        let [other, save] = buttons(width);
        let bold = style(14.0, 620.0, Align::Center);
        c.pill(other, &c.white(0.14)?);
        c.text.draw(c.dc, if self.had { tr("Remove time") } else { tr("Cancel") }, bold, other, &c.white(1.0)?)?;
        let ready = self.ready(now).is_some();
        c.pill(save, &c.white(if ready { 0.95 } else { 0.1 })?);
        let ink = if ready { c.color(crate::theme::inverse(), 1.0)? } else { c.white(0.4)? };
        c.text.draw(c.dc, tr("Save"), bold, save, &ink)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::EXPANDED_WIDTH as W;

    fn at(text: &str) -> Stamp {
        Stamp::read(text).unwrap()
    }

    fn edit(due: Option<&str>, repeat: Repeat) -> (Edit, Stamp) {
        let now = at("2026-12-25 14:20");
        (Edit::new(7, "Call", due.map(at), repeat, now), now)
    }

    #[test]
    fn it_begins_with_a_time_that_makes_sense() {
        assert_eq!(edit(None, Repeat::Once).0.at.text(), "2026-12-25 15:00");
        assert_eq!(Edit::new(0, "", None, Repeat::Once, at("2026-12-31 23:30")).at.text(), "2027-01-01 00:00");
        assert_eq!(edit(Some("2027-01-02 08:15"), Repeat::Once).0.at.text(), "2027-01-02 08:15");
        // One that is over: again soon, or when it comes back.
        assert_eq!(edit(Some("2026-12-24 08:15"), Repeat::Once).0.at.text(), "2026-12-25 15:00");
        assert_eq!(edit(Some("2026-12-24 08:15"), Repeat::Daily).0.at.text(), "2026-12-26 08:15");
        assert!(edit(Some("2026-12-24 08:15"), Repeat::Once).0.had && !edit(None, Repeat::Daily).0.had);
    }

    #[test]
    fn arrows_and_scrolling_change_one_line_each() {
        let (mut e, now) = edit(Some("2026-12-31 23:58"), Repeat::Once);
        e.step(Line::Minute, true, now);
        assert_eq!(e.at.text(), "2026-12-31 23:00");
        e.step(Line::Minute, false, now);
        assert_eq!(e.at.text(), "2026-12-31 23:55");
        e.step(Line::Hour, true, now);
        assert_eq!(e.at.text(), "2026-12-31 00:55");
        e.step(Line::Day, true, now);
        assert_eq!(e.at.text(), "2027-01-01 00:55");
        (0..20).for_each(|_| e.step(Line::Day, false, now));
        assert_eq!(e.at.day(), now.day());
        assert!(e.look(middle(2)) && !e.look(HEAD - 1.0) && !e.look(FOOT + 5.0));
        e.scroll(-2, now);
        assert_eq!(e.at.text(), "2026-12-25 00:53");
        e.step(Line::Repeat, false, now);
        assert_eq!(e.repeat, Repeat::Weekly);
        e.step(Line::Repeat, true, now);
        assert_eq!(e.repeat, Repeat::Once);
    }

    #[test]
    fn a_time_that_is_over_is_only_saved_when_it_comes_back() {
        let (mut e, now) = edit(None, Repeat::Once);
        let save = (W - PAD - 5.0, FOOT + 5.0);
        assert_eq!(e.press(save, W, now), Some(Press::Save(at("2026-12-25 15:00"), Repeat::Once)));
        e.at = at("2026-12-25 14:20");
        assert_eq!(e.press(save, W, now), None);
        // The 25th is a Friday.
        e.repeat = Repeat::Weekdays;
        assert_eq!(e.press(save, W, now), Some(Press::Save(at("2026-12-28 14:20"), Repeat::Weekdays)));
    }

    #[test]
    fn presses_find_what_is_there() {
        let (e, now) = edit(None, Repeat::Once);
        let [back, on] = arrows(W);
        assert_eq!(e.press((on, middle(1)), W, now), Some(Press::Step { at: (on, middle(1)), line: Line::Hour, on: true }));
        assert_eq!(e.press((back, middle(3)), W, now), Some(Press::Step { at: (back, middle(3)), line: Line::Repeat, on: false }));
        assert_eq!(e.press((PAD + 5.0, 24.0), W, now), Some(Press::Back));
        assert_eq!(e.press((PAD + 5.0, FOOT + 5.0), W, now), Some(Press::Back));
        assert_eq!(edit(Some("2027-01-02 08:15"), Repeat::Once).0.press((PAD + 5.0, FOOT + 5.0), W, now), Some(Press::Remove));
        assert_eq!(e.press((W / 2.0, 24.0), W, now), None);
        assert_eq!(e.press((PAD + 40.0, middle(0)), W, now), None);
    }
}
