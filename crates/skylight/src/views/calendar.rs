//! A month at a glance, to see which day a date is. It needs no account and no
//! network.

use super::clock::{day, first_day};
use super::due::{self, Repeat};
use super::parts::{self, icon};
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::{self, fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align, Style};
use crate::shape::Shape;
use crate::sources::ai::now;
use crate::ui::{Layer, Ui};
use windows::core::{Interface, Result};

const PAD: f32 = 22.0;
/// Middle of the title and the arrows.
const TOP: f32 = 24.0;
/// Where the names of the days are, and the days below them.
const NAMES: (f32, f32) = (44.0, 18.0);
const HEAD: f32 = 65.0;
const ROW: f32 = 29.0;
/// Six weeks hold any month, so the card and its arrows stay where they are.
const WEEKS: usize = 6;
const TALL: f32 = HEAD + ROW * WEEKS as f32 + 14.0;
const COMPACT: f32 = 204.0;
/// Half the room around an arrow that still counts.
const NEAR: f32 = 16.0;
/// Scrolled this far, it is the next month. One notch of a wheel.
const STEP: f32 = 48.0;
const MARK: f32 = 13.0;
const BACK: Style = style(12.0, 600.0, Align::Center);
const DOT: f32 = 1.8;
const RED: (f32, f32, f32) = (1.0, 0.27, 0.23);

pub const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

/// A month, counted from the first one of the year 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Month(i32);

impl Month {
    fn new(year: i32, month: u32) -> Self {
        Self(year * 12 + month as i32 - 1)
    }

    fn year(self) -> i32 {
        self.0.div_euclid(12)
    }

    /// From 0 for January.
    fn index(self) -> usize {
        self.0.rem_euclid(12) as usize
    }

    /// Another one, within the years that are written with up to four digits.
    fn on(self, by: i32) -> Self {
        Self(self.0.saturating_add(by).clamp(12, 9999 * 12 + 11))
    }

    fn days(self) -> i32 {
        let year = self.year();
        match self.index() {
            1 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
            1 => 28,
            3 | 5 | 8 | 10 => 30,
            _ => 31,
        }
    }

    /// The weekday of its first day, from 0 for Sunday.
    fn starts(self) -> usize {
        const SHIFT: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        // A year that begins in March has its leap day at the end.
        let year = self.year() - i32::from(self.index() < 2);
        (year + year / 4 - year / 100 + year / 400 + SHIFT[self.index()] + 1).rem_euclid(7) as usize
    }

    /// The days on the card, from the first of its weeks, with the month of
    /// each. The ends are of the months around it.
    fn cells(self, first: usize) -> impl Iterator<Item = (Month, i32)> {
        let before = ((self.starts() + 7 - first) % 7) as i32;
        let (last, days) = (Month(self.0 - 1), self.days());
        (0..(WEEKS * 7) as i32).map(move |i| match i - before + 1 {
            n if n < 1 => (last, last.days() + n),
            n if n > days => (Month(self.0 + 1), n - days),
            n => (self, n),
        })
    }

    /// One of its days, counted from the first one of 1970.
    fn day(self, day: i32) -> i64 {
        due::days(self.year(), self.index() as u32 + 1, day as u32)
    }

    fn title(self) -> String {
        fill(tr("{month} {year}"), &[("month", &tr(MONTHS[self.index()])), ("year", &self.year())])
    }
}

/// The month and the day of a date such as 2026-12-31.
fn read(date: &str) -> Option<(Month, i32)> {
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    ((1..=9999).contains(&year) && (1..=12).contains(&month)).then(|| (Month::new(year, month), day))
}

/// How many months to go on after scrolling `by`, with what is left in `rest`.
pub fn turn(rest: &mut f32, by: f32) -> i32 {
    if *rest * by < 0.0 {
        *rest = 0.0;
    }
    *rest += by;
    let months = (*rest / STEP).trunc();
    *rest -= months * STEP;
    months as i32
}

/// Where the arrows are on a card this wide, back and on.
fn arrows(width: f32) -> [f32; 2] {
    [width - PAD - 44.0, width - PAD - 10.0]
}

pub struct Calendar {
    /// Width of the open card, and where on the canvas it starts.
    wide_card: f32,
    from: f32,
    today: (Month, i32),
    shown: Month,
    /// The day a week begins on, from 0 for Sunday.
    first: usize,
    /// Days with a reminder, and how each comes back.
    marks: Vec<(i64, Repeat)>,
    /// Scrolled, but short of a month.
    rest: f32,
    form: Form,
    card: Layer,
    /// The card is only ever opened, so this stays empty.
    bubble: Layer,
    bead: Bead,
    /// The button back to this month, and where it is while another is shown.
    back: Bead,
    back_at: Option<(f32, f32, f32, f32)>,
}

impl Calendar {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        // It gets its size, and the memory for that, when it is first opened.
        let card = ui.layer((1.0, 1.0), |_| Ok(()))?;
        let today = (Month::new(1970, 1), 1);
        let me = Self {
            wide_card: W,
            from: left(W),
            today,
            shown: today.0,
            first: 0,
            marks: vec![],
            rest: 0.0,
            form: Form::Hidden,
            back: Bead::button(ui, &card.visual.cast()?)?,
            back_at: None,
            card,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            bead: Bead::new(ui, &main.content)?,
        };
        me.card.visual.SetOffset(ui.v3((me.from, 0.0)))?;
        main.content.Children()?.InsertAtTop(&me.card.visual)?;
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    /// Looks whether a new day has begun, while it is open.
    pub fn roll(&mut self, ui: &Ui) -> Result<()> {
        let Some(today) = read(&day(now())).filter(|t| self.form == Form::Expanded && *t != self.today) else {
            return Ok(());
        };
        // Someone who looks at this month still does when the next one begins.
        if self.shown == self.today.0 {
            self.shown = today.0;
        }
        self.today = today;
        self.draw(ui)
    }

    /// The days that get a dot.
    pub fn mark(&mut self, ui: &Ui, marks: Vec<(i64, Repeat)>) -> Result<()> {
        if marks == self.marks {
            return Ok(());
        }
        self.marks = marks;
        self.draw(ui)
    }

    fn show(&mut self, ui: &Ui, month: Month) -> Result<()> {
        if month == self.shown {
            return Ok(());
        }
        self.shown = month;
        self.draw(ui)
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        if self.form != Form::Expanded {
            return Ok(());
        }
        let (width, shown, today, first) = (self.wide_card, self.shown, self.today, self.first);
        self.card.resize(ui, (width, TALL))?;
        let arrows = arrows(width);
        let marks = &self.marks;
        self.back_at = None;
        if shown == today.0 {
            self.back.hide()?;
        } else {
            let wide = ui.text.width(tr("Today"), BACK)?.ceil() + 24.0;
            let area = (arrows[0] - NEAR - 6.0 - wide, TOP - 12.0, wide, 24.0);
            self.back.write(ui, self.from, area, |c| {
                c.text.draw(c.dc, tr("Today"), BACK, (0.0, 3.0, wide, 18.0), &c.white(0.85)?)
            })?;
            self.back_at = Some(area);
        }
        let title_wide = self.back_at.map_or(arrows[0] - NEAR, |a| a.0) - PAD - 8.0;
        self.card.redraw(ui, |c| {
            parts::title(c, &shown.title(), (PAD, TOP - 10.0, title_wide, 20.0))?;
            icon(c, &icons::BACK, (arrows[0], TOP), 18.0, 0.7)?;
            icon(c, &icons::MORE, (arrows[1], TOP), 18.0, 0.7)?;
            let cell = (width - PAD * 2.0) / 7.0;
            for i in 0..7 {
                let at = (first + i) % 7;
                let name = i18n::current().weekday(at).unwrap_or(DAYS[at]);
                let look = c.text.fit(name, style(11.5, 600.0, Align::Center), cell - 4.0)?;
                c.text.draw(c.dc, name, look, (PAD + cell * i as f32, NAMES.0, cell, NAMES.1), &c.white(0.5)?)?;
            }
            for (i, (month, day)) in shown.cells(first).enumerate() {
                let x = PAD + cell * (i % 7) as f32;
                let y = HEAD + ROW * (i / 7) as f32;
                let mut heavy = 520.0;
                let mut ink = c.white(if month == shown { 0.95 } else { 0.28 })?;
                if (month, day) == today {
                    let tint = parts::theme_tint().unwrap_or(crate::theme::accent(RED));
                    c.disc((x + cell / 2.0, y + ROW / 2.0), MARK, &c.color(tint, 1.0)?);
                    // Some themes have a pale one.
                    let pale = 0.3 * tint.0 + 0.6 * tint.1 + 0.1 * tint.2 > 0.65;
                    ink = c.color(if pale { (0.1, 0.1, 0.12) } else { (1.0, 1.0, 1.0) }, 1.0)?;
                    heavy = 700.0;
                }
                c.text.draw(c.dc, &day.to_string(), style(13.5, heavy, Align::Center), (x, y, cell, ROW), &ink)?;
                let on = month.day(day);
                if marks.iter().any(|(from, repeat)| repeat.falls(*from, on)) {
                    // On the mark of today it takes the colour of the number.
                    c.disc((x + cell / 2.0, y + ROW - 5.0), DOT, &ink);
                }
            }
            Ok(())
        })
    }

    fn pressed(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let on_back = |(l, t, w, h): (f32, f32, f32, f32)| (l..l + w).contains(&x) && (t..t + h).contains(&y);
        if self.back_at.is_some_and(on_back) {
            self.show(ui, self.today.0)?;
            return Ok(true);
        }
        if (y - TOP).abs() > NEAR {
            return Ok(false);
        }
        for (at, by) in arrows(self.wide_card).into_iter().zip([-1, 1]) {
            if (x - at).abs() <= NEAR {
                self.bead.press(ui, (self.from + at, TOP), NEAR)?;
                self.show(ui, self.shown.on(by))?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Activity for Calendar {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, TALL) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        // It always opens at this month.
        if form == Form::Expanded && self.form != form {
            self.today = read(&day(now())).unwrap_or(self.today);
            self.shown = self.today.0;
            self.first = first_day();
            self.rest = 0.0;
        }
        self.form = form;
        self.draw(ui)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if (self.from, self.wide_card) == (col.from, col.width) {
            return Ok(());
        }
        (self.from, self.wide_card) = (col.from, col.width);
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        Some(&self.bead)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        // Everywhere but on a button it can be dragged.
        if what == Pointer::Down { self.pressed(ui, x, y) } else { Ok(false) }
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let months = turn(&mut self.rest, by);
        self.show(ui, self.shown.on(months))?;
        Ok(true)
    }

    /// There is always another month, so the title is left to close the island.
    fn scrolls_at(&self, _: f32, y: f32) -> bool {
        y >= NAMES.0
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_have_the_right_days() {
        for (year, month, days, starts) in [
            (2026, 12, 31, 2), (2027, 1, 31, 5), (2026, 2, 28, 0), (2024, 2, 29, 4), (2000, 2, 29, 2), (1900, 2, 28, 4), (1970, 1, 31, 4), (2026, 11, 30, 0),
        ] {
            let m = Month::new(year, month);
            assert_eq!((m.days(), m.starts()), (days, starts), "{year}-{month}");
        }
        // Each begins on the day after the one before it ended.
        let mut m = Month::new(1, 1);
        while m.on(1) != m {
            assert_eq!(m.on(1).starts(), (m.starts() + m.days() as usize) % 7, "{m:?}");
            m = m.on(1);
        }
        assert_eq!((m.year(), m.index()), (9999, 11));
    }

    #[test]
    fn going_on_stays_within_the_years() {
        let december = Month::new(2026, 12);
        assert_eq!(december.on(1), Month::new(2027, 1));
        assert_eq!(december.on(-12), Month::new(2025, 12));
        assert_eq!(december.on(i32::MIN), Month::new(1, 1));
        assert_eq!(december.on(i32::MAX), Month::new(9999, 12));
    }

    #[test]
    fn six_weeks_hold_every_month_whatever_day_they_begin_on() {
        for first in 0..7 {
            for month in (0..28 * 12).map(|n| Month::new(2000, 1).on(n)) {
                let all: Vec<_> = month.cells(first).collect();
                assert_eq!(all.len(), 42);
                let own: Vec<i32> = all.iter().filter(|c| c.0 == month).map(|c| c.1).collect();
                assert_eq!(own, (1..=month.days()).collect::<Vec<_>>());
                // Its first day is in the first week, under its own name.
                let at = all.iter().position(|c| *c == (month, 1)).unwrap();
                assert!(at < 7);
                assert_eq!((first + at) % 7, month.starts());
                // One day after another, also from one month to the next.
                for pair in all.windows(2) {
                    let next = if pair[0].1 == pair[0].0.days() { (pair[0].0.on(1), 1) } else { (pair[0].0, pair[0].1 + 1) };
                    assert_eq!(pair[1], next);
                }
            }
        }
    }

    #[test]
    fn dates_are_read_and_nonsense_is_not() {
        assert_eq!(read("2026-12-26"), Some((Month::new(2026, 12), 26)));
        for odd in ["", "2026", "2026-13-01", "2026-00-01", "0-1-1", "a-b-c"] {
            assert_eq!(read(odd), None, "{odd}");
        }
        // And what the system says is one of them.
        assert!(read(&day(now())).is_some());
        assert!(first_day() < 7);
    }

    #[test]
    fn a_notch_is_a_month_and_a_touchpad_adds_up() {
        let mut rest = 0.0;
        for _ in 0..500 {
            assert_eq!(turn(&mut rest, 120.0 * 0.4), 1);
        }
        rest = 0.0;
        assert_eq!((0..12).map(|_| turn(&mut rest, 10.0)).sum::<i32>(), 2);
        // Turning round starts anew.
        assert_eq!(turn(&mut rest, -47.0), 0);
        assert_eq!(turn(&mut rest, -47.0), -1);
    }

    #[test]
    fn every_language_names_the_months() {
        for lang in i18n::LANGUAGES.iter().filter(|l| l.code != "en") {
            for word in MONTHS.into_iter().chain(["{month} {year}", "Today", "Calendar"]) {
                assert!(lang.lookup(word).is_some(), "{}: {word}", lang.code);
            }
            assert!((0..7).all(|d| lang.weekday(d).is_some()), "{}", lang.code);
        }
    }
}
