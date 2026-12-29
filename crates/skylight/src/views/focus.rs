//! Focus timer: work, break, and round again.

use super::parts::icon;
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::tr;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::ai::now;
use crate::ui::{Layer, Ui};
use windows::core::Result;

const PAD: f32 = 22.0;
const TALL: f32 = 92.0;
const COMPACT: f32 = 204.0;
const ORANGE: (f32, f32, f32) = (1.0, 0.62, 0.04);
const GREEN: (f32, f32, f32) = (0.19, 0.82, 0.35);
/// Woken this late, the round is over rather than finished.
const MISSED: i64 = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Ready,
    /// Ends at this Unix second. Wall time, so sleep does not stretch it.
    Running(i64),
    Paused(i64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Work,
    Break,
}

/// The timer without any drawing. Lengths are in seconds.
struct Clock {
    work: i64,
    rest: i64,
    resting: bool,
    state: State,
}

impl Clock {
    fn length(&self) -> i64 {
        if self.resting { self.rest } else { self.work }
    }

    fn left(&self, now: i64) -> i64 {
        match self.state {
            State::Ready => self.length(),
            State::Running(end) => (end - now).max(0),
            State::Paused(left) => left,
        }
    }

    fn toggle(&mut self, now: i64) {
        self.state = match self.state {
            State::Running(_) => State::Paused(self.left(now)),
            _ => State::Running(now + self.left(now)),
        };
    }

    fn stop(&mut self) {
        self.state = State::Ready;
        self.resting = false;
    }

    fn skip(&mut self, now: i64) -> Change {
        self.resting = !self.resting;
        self.state = State::Running(now + self.length());
        if self.resting { Change::Break } else { Change::Work }
    }

    fn tick(&mut self, now: i64) -> Option<Change> {
        let State::Running(end) = self.state else { return None };
        if now >= end + MISSED {
            self.stop();
            return None;
        }
        (now >= end).then(|| self.skip(now))
    }
}

/// Where play, skip and stop are on a card this wide.
fn buttons(width: f32) -> [f32; 3] {
    let stop = width - PAD - 14.0;
    [stop - 98.0, stop - 48.0, stop]
}

pub struct Focus {
    /// Width of the open card.
    wide_card: f32,
    clock: Clock,
    form: Form,
    /// What a button changed, for the app to pick up.
    change: Option<Change>,
    card: Layer,
    pill: Layer,
    bubble: Layer,
    bead: Bead,
}

impl Focus {
    /// Lengths in minutes.
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape, work: u32, rest: u32) -> Result<Self> {
        let me = Self {
            wide_card: W,
            clock: Clock { work: work as i64 * 60, rest: rest as i64 * 60, resting: false, state: State::Ready },
            form: Form::Hidden,
            change: None,
            card: ui.layer((W, TALL), |_| Ok(()))?,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            bead: Bead::new(ui, &main.content)?,
        };
        for (layer, w) in [(&me.card, W), (&me.pill, COMPACT)] {
            layer.visual.SetOffset(ui.v3((left(w), 0.0)))?;
            main.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    /// New lengths in minutes. A round that runs keeps its end.
    pub fn lengths(&mut self, ui: &Ui, work: u32, rest: u32) -> Result<()> {
        (self.clock.work, self.clock.rest) = (work as i64 * 60, rest as i64 * 60);
        self.draw(ui)
    }

    /// The Unix second when the round ends if it runs, the seconds left if it does
    /// not, and whether it is a break.
    pub fn told(&self) -> (Option<i64>, Option<i64>, bool) {
        let until = match self.clock.state {
            State::Running(end) => Some(end),
            _ => None,
        };
        let left = until.is_none().then(|| self.clock.left(now()));
        (until, left, self.clock.resting)
    }

    pub fn length(&self) -> i64 {
        self.clock.length()
    }

    pub fn live(&self) -> bool {
        self.clock.state != State::Ready
    }

    pub fn running(&self) -> bool {
        matches!(self.clock.state, State::Running(_))
    }

    pub fn toggle(&mut self, ui: &Ui) -> Result<()> {
        self.clock.toggle(now());
        self.draw(ui)
    }

    pub fn stop(&mut self, ui: &Ui) -> Result<()> {
        self.clock.stop();
        self.draw(ui)
    }

    pub fn tick(&mut self, ui: &Ui) -> Result<Option<Change>> {
        let change = self.clock.tick(now());
        self.draw(ui)?;
        Ok(change)
    }

    /// Work or break started through a button since the last call.
    pub fn take_change(&mut self) -> Option<Change> {
        self.change.take()
    }

    fn draw(&self, ui: &Ui) -> Result<()> {
        let left = self.clock.left(now());
        let part = left as f32 / self.clock.length().max(1) as f32;
        let tint = if self.clock.resting { GREEN } else { ORANGE };
        let time = format!("{}:{:02}", left / 60, left % 60);
        let small = (PILL / 2.0, PILL / 2.0);
        match self.form {
            Form::Hidden | Form::Bar(_) | Form::Wings(..) | Form::Step => self.bubble.redraw(ui, |c| {
                c.arc(small, 12.5, 2.4, 1.0, &c.color(tint, 0.25)?)?;
                c.arc(small, 12.5, 2.4, part, &c.color(tint, 1.0)?)?;
                let minutes = format!("{}", (left + 59) / 60);
                c.text.draw(c.dc, &minutes, style(11.5, 680.0, Align::Center), (0.0, 0.0, PILL, PILL), &c.white(1.0)?)
            }),
            Form::Compact => self.pill.redraw(ui, |c| {
                c.arc((small.0 + 1.0, small.1), 8.5, 2.8, 1.0, &c.color(tint, 0.25)?)?;
                c.arc((small.0 + 1.0, small.1), 8.5, 2.8, part, &c.color(tint, 1.0)?)?;
                let area = (COMPACT - 74.0, 0.0, 60.0, PILL);
                c.text.draw(c.dc, &time, style(14.0, 600.0, Align::Right), area, &c.color(tint, 1.0)?)
            }),
            Form::Expanded => self.card.redraw(ui, |c| {
                let name = if self.clock.resting { tr("Break") } else { tr("Focus") };
                c.text.draw(c.dc, name, style(14.0, 600.0, Align::Left), (PAD, 16.0, 150.0, 20.0), &c.color(tint, 1.0)?)?;
                c.text.draw(c.dc, &time, style(34.0, 600.0, Align::Left), (PAD, 34.0, 160.0, 42.0), &c.white(1.0)?)?;
                let y = TALL / 2.0;
                let [play, skip, stop] = buttons(self.wide_card);
                c.disc((play, y), 21.0, &c.color(tint, 0.25)?);
                icon(c, if self.running() { &icons::PAUSE } else { &icons::PLAY }, (play, y), 24.0, 1.0)?;
                icon(c, &icons::NEXT, (skip, y), 24.0, 0.85)?;
                icon(c, &icons::CROSS, (stop, y), 22.0, if self.live() { 0.85 } else { 0.25 })
            }),
        }
    }
}

impl Activity for Focus {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, TALL) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        self.form = form;
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide_card == col.width {
            return Ok(());
        }
        self.wide_card = col.width;
        self.card.resize(ui, (col.width, TALL))?;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        Some(&self.bead)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, _: f32) -> Result<bool> {
        let mut hit = false;
        let [play, skip, stop] = buttons(self.wide_card);
        if what == Pointer::Down {
            let near = [(play, 25.0), (skip, 21.0), (stop, 21.0)].into_iter().find(|b| (x - b.0).abs() <= 24.0);
            hit = near.is_some();
            if let Some((middle, radius)) = near {
                self.bead.press(ui, (left(self.wide_card) + middle, TALL / 2.0), radius)?;
            }
            if (x - play).abs() <= 25.0 {
                let fresh = !self.live();
                self.toggle(ui)?;
                self.change = fresh.then_some(Change::Work);
            } else if (x - skip).abs() <= 24.0 {
                self.change = Some(self.clock.skip(now()));
                self.draw(ui)?;
            } else if (x - stop).abs() <= 24.0 {
                self.stop(ui)?;
            }
        }
        // Everywhere else it can be dragged.
        Ok(hit)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> Clock {
        Clock { work: 100, rest: 20, resting: false, state: State::Ready }
    }

    #[test]
    fn rounds_alternate() {
        let mut c = clock();
        c.toggle(0);
        assert_eq!((c.tick(99), c.left(99)), (None, 1));
        assert_eq!(c.tick(100), Some(Change::Break));
        assert_eq!((c.left(110), c.tick(120)), (10, Some(Change::Work)));
    }

    #[test]
    fn pausing_keeps_the_time_left() {
        let mut c = clock();
        c.toggle(0);
        c.toggle(30);
        assert_eq!((c.left(9999), c.tick(9999)), (70, None));
        c.toggle(1000);
        assert_eq!(c.left(1010), 60);
    }

    #[test]
    fn sleeping_through_the_end_stops_it() {
        let mut c = clock();
        c.toggle(0);
        assert_eq!(c.tick(100 + MISSED), None);
        assert_eq!(c.state, State::Ready);
    }
}
