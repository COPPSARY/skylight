//! A task that is due, with "Done" and "Later". Several come one after another.

use super::parts::tinted;
use super::todo::{label, Told};
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::{fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align, Style};
use crate::shape::Shape;
use crate::sources::ai::now;
use crate::ui::{Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::Result;

const PAD: f32 = 22.0;
const ICON: f32 = 42.0;
const TEXT_X: f32 = PAD + ICON + 14.0;
const BUTTON: f32 = 36.0;
const TASK: Style = style(16.0, 620.0, Align::Left);
/// A long task is cut after about three lines.
const MOST: f32 = 66.0;
const ORANGE: (f32, f32, f32) = (1.0, 0.62, 0.04);
/// Clicks this soon were meant for something else.
const SETTLE: Duration = Duration::from_millis(500);

pub struct Reminder {
    /// The first is the one on show.
    all: Vec<Told>,
    /// The task that was answered, and whether it is done.
    answer: Option<(u32, bool)>,
    shown: Option<Instant>,
    /// How high the text of the task is.
    text: f32,
    wide: f32,
    card: Layer,
    bubble: Layer,
}

/// Where the buttons begin, below a text this high.
fn head(text: f32) -> f32 {
    (16.0 + text + 22.0 + 14.0_f32).max(78.0)
}

/// "Later" and "Done".
fn buttons(width: f32, top: f32) -> [(f32, f32, f32, f32); 2] {
    let w = (width - PAD * 2.0 - 10.0) / 2.0;
    [(PAD, top, w, BUTTON), (PAD + w + 10.0, top, w, BUTTON)]
}

/// True for "Done".
fn pressed((x, y): (f32, f32), width: f32, top: f32) -> Option<bool> {
    let on = |(l, t, w, h): (f32, f32, f32, f32)| (l..=l + w).contains(&x) && (t..=t + h).contains(&y);
    buttons(width, top).into_iter().position(on).map(|i| i == 1)
}

impl Reminder {
    pub fn new(ui: &Ui, main: &Shape) -> Result<Self> {
        let card = ui.layer((1.0, 1.0), |_| Ok(()))?;
        card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&card.visual)?;
        let bubble = ui.layer((PILL, PILL), |_| Ok(()))?;
        Ok(Self { all: vec![], answer: None, shown: None, text: 0.0, wide: W, card, bubble })
    }

    pub fn add(&mut self, ui: &Ui, told: Vec<Told>) -> Result<()> {
        for one in told {
            // Said again before the last time was answered.
            self.all.retain(|t| t.id != one.id || self.shown.is_some());
            if self.all.iter().all(|t| t.id != one.id) {
                self.all.push(one);
            }
        }
        self.draw(ui)
    }

    pub fn any(&self) -> bool {
        !self.all.is_empty()
    }

    /// Done with the one on show.
    pub fn next(&mut self, ui: &Ui) -> Result<()> {
        if !self.all.is_empty() {
            self.all.remove(0);
        }
        self.shown = self.shown.map(|_| Instant::now());
        self.draw(ui)
    }

    /// Nothing is left to say, as the list was turned off.
    pub fn clear(&mut self) {
        self.all.clear();
    }

    /// What was pressed since the last call.
    pub fn take(&mut self) -> Option<(u32, bool)> {
        self.answer.take()
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        // The last one stays to be seen while the card closes.
        let Some(told) = self.all.first() else { return Ok(()) };
        let width = self.wide;
        let w = width - TEXT_X - PAD;
        self.text = ui.text.height(&told.text, TASK, w)?.ceil().min(MOST);
        let (text, top) = (self.text, head(self.text));
        self.card.resize(ui, (width, top + BUTTON + 16.0))?;
        let mut note = label(told.at, super::due::Stamp::at(now()));
        if self.all.len() > 1 {
            note += &fill(tr(" \u{b7} {} more"), &[("", &(self.all.len() - 1))]);
        }
        self.card.redraw(ui, |c| {
            let at = (PAD + ICON / 2.0, top / 2.0 + 1.0);
            c.disc(at, ICON / 2.0, &c.color(ORANGE, 0.2)?);
            tinted(c, &icons::BELL, at, 25.0, ORANGE, 1.0)?;
            // In the middle beside the bell, when it is short.
            let y = ((top - 14.0 - text - 22.0) / 2.0 + 7.0).max(16.0);
            c.text.wrap(c.dc, &told.text, TASK, (TEXT_X, y, w, text), &c.white(1.0)?)?;
            c.text.draw(c.dc, &note, style(14.0, 450.0, Align::Left), (TEXT_X, y + text + 1.0, w, 20.0), &c.white(0.6)?)?;
            let bold = style(14.5, 620.0, Align::Center);
            let [later, done] = buttons(width, top);
            c.pill(later, &c.white(0.14)?);
            c.text.draw(c.dc, tr("Later"), bold, later, &c.white(1.0)?)?;
            c.pill(done, &c.white(0.95)?);
            c.text.draw(c.dc, tr("Done"), bold, done, &c.color(crate::theme::inverse(), 1.0)?)
        })
    }
}

impl Activity for Reminder {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide, head(self.text) + BUTTON + 16.0) } else { (126.0, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let open = form == Form::Expanded;
        self.shown = if open { self.shown.or_else(|| Some(Instant::now())) } else { None };
        self.card.show(ui, open)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide == col.width {
            return Ok(());
        }
        self.wide = col.width;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    /// Never detaches, but every activity has one.
    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    /// Only the buttons answer, so a stray click finishes nothing.
    fn pointer(&mut self, _: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        if what == Pointer::Down && self.shown.is_some_and(|s| s.elapsed() >= SETTLE) {
            let done = pressed((x, y), self.wide, head(self.text));
            self.answer = self.all.first().zip(done).map(|(t, done)| (t.id, done));
        }
        Ok(what == Pointer::Down)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_buttons_answer() {
        let top = head(22.0);
        let y = top + BUTTON / 2.0;
        assert_eq!(pressed((PAD + 5.0, y), W, top), Some(false));
        assert_eq!(pressed((W - PAD - 5.0, y), W, top), Some(true));
        for at in [(W / 2.0, y), (W - PAD - 5.0, top - 2.0), (5.0, y), (W + 40.0, y)] {
            assert_eq!(pressed(at, W, top), None);
        }
        // A longer task pushes them down.
        assert!(head(MOST) > top);
    }
}
