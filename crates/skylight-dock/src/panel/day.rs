//! What came in, and the month. The month stays where it is, whatever comes.

use super::{NOTE, PAD, TEXT};
use crate::motion::{Rgb, Ui};
use crate::render::text::{style, Align, Style};
use crate::render::Canvas;
use std::collections::HashMap;
use windows::core::{Result, PCWSTR};
use windows::Win32::Globalization::*;
use windows::UI::Composition::CompositionSurfaceBrush;

type Area = (f32, f32, f32, f32);

pub const WIDE: f32 = 384.0;
const HIGH: f32 = 660.0;
/// The line above what came in.
pub const HEAD: f32 = 48.0;
const NOTE_HIGH: f32 = 74.0;
pub const PICTURE: f32 = 30.0;
const BUTTON: f32 = 32.0;
/// The month: its name, the days of the week, and six weeks.
const NAME: f32 = 44.0;
const WEEK: f32 = 22.0;
const DAY: f32 = 33.0;
const MONTH: f32 = NAME + WEEK + DAY * 6.0 + PAD + 4.0;
const BIG: Style = style(15.5, 640.0, Align::Left);
const STRONG: Style = style(13.0, 620.0, Align::Left);
const SMALL: Style = style(11.5, 520.0, Align::Right);
const NUMBER: Style = style(13.0, 500.0, Align::Center);
const TODAY: Style = style(13.0, 700.0, Align::Center);
const LETTER: Style = style(11.0, 600.0, Align::Center);
const EMPTY: Style = style(13.0, 500.0, Align::Center);
const BLUE: Rgb = (0.04, 0.52, 1.0);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub id: u32,
    /// Its id, and what it is called.
    pub app: String,
    pub from: String,
    pub title: String,
    pub text: String,
    /// How long it is there, in seconds.
    pub age: i64,
}

#[derive(Default)]
pub struct Day {
    pub notes: Vec<Note>,
    /// Windows answered.
    pub known: bool,
    /// Windows does not let anyone read them.
    pub closed: bool,
    pub quiet: Option<bool>,
    pub today: (i32, u32, u32),
    /// The month that is shown.
    pub month: (i32, u32),
    /// The first day of a week here, where 0 is Monday.
    first: u32,
    pub high: f32,
    pub pics: HashMap<String, CompositionSurfaceBrush>,
    /// Taken away since it opened, by their ids.
    pub gone: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    Open(usize),
    Quiet,
    Clear,
    Today,
    Month(i32),
}

const BUTTONS: [Does; 5] = [Does::Quiet, Does::Clear, Does::Today, Does::Month(-1), Does::Month(1)];

fn days((year, month): (i32, u32)) -> u32 {
    match month { 2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29, 2 => 28, 4 | 6 | 9 | 11 => 30, _ => 31 }
}

/// The day of the week of the first of a month, where 0 is Monday.
fn begins((year, month): (i32, u32)) -> u32 {
    const SHIFT: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    (y + y / 4 - y / 100 + y / 400 + SHIFT[month as usize - 1]).rem_euclid(7) as u32
}

fn moved((year, month): (i32, u32), by: i32) -> (i32, u32) {
    let all = year * 12 + month as i32 - 1 + by;
    (all.div_euclid(12).clamp(1601, 9999), all.rem_euclid(12) as u32 + 1)
}

/// The 42 days shown for a month, and whether each belongs to it.
fn weeks(month: (i32, u32), first: u32) -> Vec<(u32, bool)> {
    let before = (begins(month) + 7 - first) % 7;
    let (last, n) = (days(moved(month, -1)), days(month));
    (0..42).map(|i| match i {
        _ if i < before => (last - before + i + 1, false),
        _ if i < before + n => (i - before + 1, true),
        _ => (i - before - n + 1, false),
    }).collect()
}

/// How long ago something was, in few letters.
fn ago(s: i64) -> String {
    match s { ..60 => "now".into(), ..3600 => format!("{} min", s / 60), ..86400 => format!("{} h", s / 3600), _ => format!("{} d", s / 86400) }
}

/// What Windows calls something about dates, in the language of the user.
fn named(what: u32) -> String {
    let mut text = [0u16; 80];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut text)) };
    String::from_utf16_lossy(&text[..(n.max(1) - 1) as usize])
}

impl Day {
    /// `room` is how much there is above the dock.
    pub fn new(room: f32, today: (i32, u32, u32), quiet: Option<bool>) -> Self {
        let first = named(LOCALE_IFIRSTDAYOFWEEK).parse().unwrap_or(0);
        Self { high: room.min(HIGH), today, month: (today.0, today.1), quiet, first, ..Default::default() }
    }

    /// Where what came in goes.
    pub fn view(&self) -> Area {
        (PAD, HEAD, WIDE - PAD * 2.0, self.high - HEAD - MONTH - 6.0)
    }

    pub fn heights(&self) -> impl Iterator<Item = f32> + '_ {
        self.notes.iter().map(|_| NOTE_HIGH)
    }

    pub fn places(&self) -> Vec<Area> {
        (0..self.notes.len()).map(|i| (0.0, i as f32 * NOTE_HIGH, self.view().2, NOTE_HIGH)).collect()
    }

    /// Where the buttons are, from the corner of the pane.
    pub fn buttons(&self) -> [Area; 5] {
        let (top, month) = ((HEAD - BUTTON) / 2.0 + 2.0, self.high - MONTH + (NAME - BUTTON) / 2.0);
        let right = |n: f32| WIDE - PAD - 4.0 - BUTTON * n - 4.0 * (n - 1.0);
        [(right(2.0), top, BUTTON, BUTTON), (right(1.0), top, BUTTON, BUTTON), (PAD + 4.0, month, 210.0, BUTTON),
            (right(2.0), month, BUTTON, BUTTON), (right(1.0), month, BUTTON, BUTTON)]
    }

    pub fn does(&self, i: usize) -> Option<Does> {
        if i < self.notes.len() { Some(Does::Open(i)) } else { BUTTONS.get(i - self.notes.len()).copied() }
    }

    /// Whether these look like those that are shown.
    pub fn same(&self, all: &[Note]) -> bool {
        self.notes.len() == all.len() && self.notes.iter().zip(all).all(|(a, b)| a.id == b.id && ago(a.age) == ago(b.age))
    }

    pub fn turn(&mut self, by: i32) {
        self.month = moved(self.month, by);
    }

    /// All but what scrolls.
    pub fn paint(&self, ui: &Ui, c: &Canvas, ink: Rgb) -> Result<()> {
        let (full, soft, faint) = (c.color(ink, 0.95)?, c.color(ink, 0.56)?, c.color(ink, 0.13)?);
        ui.text.draw(c.dc, "Notifications", BIG, (PAD + 12.0, 2.0, 200.0, HEAD), &full)?;
        let [quiet, clear, name, back, next] = self.buttons();
        if self.quiet == Some(true) {
            c.card(quiet, BUTTON / 2.0, &c.color(BLUE, 1.0)?);
            ui.text.sign(c.dc, '\u{e708}', 15.0, quiet, &c.color((1.0, 1.0, 1.0), 1.0)?)?;
        } else {
            ui.text.sign(c.dc, '\u{e708}', 15.0, quiet, if self.quiet.is_some() { &full } else { &faint })?;
        }
        ui.text.sign(c.dc, '\u{e74d}', 15.0, clear, if self.notes.is_empty() { &faint } else { &full })?;
        let (x, y, w, h) = self.view();
        if self.notes.is_empty() && self.known {
            let says = if self.closed { "Windows keeps them private. Click to change that" } else { "Nothing new" };
            ui.text.draw(c.dc, says, EMPTY, (x, y, w, h), &soft)?;
        }
        let top = self.high - MONTH;
        c.card((PAD + 10.0, top - 3.0, WIDE - PAD * 2.0 - 20.0, 1.0), 0.0, &faint);
        let title = format!("{} {}", named(LOCALE_SMONTHNAME1 + self.month.1 - 1), self.month.0);
        ui.text.draw(c.dc, &title, BIG, (name.0 + 8.0, name.1, name.2 - 8.0, name.3), &full)?;
        ui.text.sign(c.dc, '\u{e76b}', 12.0, back, &full)?;
        ui.text.sign(c.dc, '\u{e76c}', 12.0, next, &full)?;
        let wide = (WIDE - PAD * 2.0 - 8.0) / 7.0;
        let left = |i: u32| PAD + 4.0 + (i % 7) as f32 * wide;
        for i in 0..7 {
            let day = named(LOCALE_SSHORTESTDAYNAME1 + (i + self.first) % 7);
            ui.text.draw(c.dc, &day, LETTER, (left(i), top + NAME, wide, WEEK), &soft)?;
        }
        let here = (self.today.0, self.today.1) == self.month;
        let pale = c.color(ink, 0.3)?;
        for (i, (day, own)) in weeks(self.month, self.first).into_iter().enumerate() {
            let at = (left(i as u32), top + NAME + WEEK + (i / 7) as f32 * DAY, wide, DAY);
            if here && own && day == self.today.2 {
                c.disc((at.0 + wide / 2.0, at.1 + DAY / 2.0), 14.5, &c.color(BLUE, 1.0)?);
                ui.text.draw(c.dc, &day.to_string(), TODAY, at, &c.color((1.0, 1.0, 1.0), 1.0)?)?;
            } else {
                ui.text.draw(c.dc, &day.to_string(), NUMBER, at, if own { &full } else { &pale })?;
            }
        }
        Ok(())
    }

    pub fn paint_note(&self, ui: &Ui, c: &Canvas, ink: Rgb, i: usize) -> Result<()> {
        let (full, soft) = (c.color(ink, 0.95)?, c.color(ink, 0.56)?);
        let (n, w) = (&self.notes[i], self.view().2);
        if !self.pics.contains_key(&n.app) {
            ui.text.sign(c.dc, '\u{ea8f}', 18.0, (12.0, 14.0, PICTURE, PICTURE), &soft)?;
        }
        let room = w - 54.0 - 40.0;
        ui.text.draw(c.dc, &n.from, NOTE, (54.0, 7.0, room - 50.0, 17.0), &soft)?;
        ui.text.draw(c.dc, &ago(n.age), SMALL, (w - 102.0, 7.0, 62.0, 17.0), &soft)?;
        ui.text.sign(c.dc, '\u{e8bb}', 9.5, cross(w), &soft)?;
        ui.text.draw(c.dc, &n.title, STRONG, (54.0, 25.0, room + 26.0, 19.0), &full)?;
        ui.text.draw(c.dc, &n.text, TEXT, (54.0, 44.0, room + 26.0, 20.0), &full)
    }
}

/// The button on something that came in, which takes it away.
fn cross(wide: f32) -> Area {
    (wide - 32.0, 3.0, 26.0, 26.0)
}

pub fn on_cross(wide: f32, (x, y): (f32, f32)) -> bool {
    let (left, top, w, h) = cross(wide);
    (left..left + w).contains(&x) && (top..top + h).contains(&y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_are_right() {
        // The first day, where 0 is Monday.
        for (month, day, n) in [((2026, 12), 1, 31), ((2024, 2), 3, 29), ((2000, 2), 1, 29), ((1900, 2), 3, 28), ((2027, 1), 4, 31), ((2026, 11), 6, 30)] {
            assert_eq!((begins(month), days(month)), (day, n), "{month:?}");
        }
        assert_eq!((moved((2026, 12), 1), moved((2026, 1), -1), moved((2026, 5), -17)), ((2027, 1), (2025, 12), (2024, 12)));
    }

    #[test]
    fn six_weeks_hold_every_month() {
        for first in [0, 5, 6] {
            for by in 0..400 {
                let month = moved((2000, 1), by);
                let all = weeks(month, first);
                let own: Vec<u32> = all.iter().filter(|d| d.1).map(|d| d.0).collect();
                assert_eq!(own, (1..=days(month)).collect::<Vec<_>>());
                assert!(all[..7].iter().any(|d| d.1), "no empty first week");
            }
        }
    }

    #[test]
    fn everything_fits() {
        for room in [470.0, 560.0, 2000.0] {
            let d = Day::new(room, (2026, 12, 29), None);
            assert!(d.view().3 > NOTE_HIGH, "one is always whole");
            assert!(d.buttons().iter().all(|b| b.0 >= 0.0 && b.0 + b.2 <= WIDE && b.1 + b.3 <= d.high));
        }
        assert_eq!([5, 125, 7300, 200_000].map(ago), ["now", "2 min", "2 h", "2 d"]);
    }
}
