//! Memory in use: a chip in a ring beside the bar, and the largest apps when open.

use super::parts::tinted;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::{fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::memory::{App, Use};
use crate::ui::{Canvas, Layer, Ui};
use crate::launch::Place;
use windows::core::Result;

type Rgb = (f32, f32, f32);
const PAD: f32 = 22.0;
const COMPACT: f32 = 204.0;
/// The bubble is longer than a round one, to say how full in figures.
const BALL: f32 = 78.0;
const RING: f32 = 31.0;
const MIDDLE: (f32, f32) = (PAD + RING + 2.0, 60.0);
const LIST_X: f32 = PAD + RING * 2.0 + 28.0;
const LIST_Y: f32 = 20.0;
const ROW: f32 = 27.0;
const ICON: f32 = 18.0;
/// Rows of the largest apps.
const ROWS: usize = crate::sources::memory::TOP;
const TALL: f32 = LIST_Y + ROW * ROWS as f32 + 16.0;

/// From here on it is worth showing without being asked, until it is well
/// below that again.
pub const HIGH: f32 = 0.88;
pub const CALM: f32 = 0.82;

pub struct Memory {
    /// Width of the open card.
    wide_card: f32,
    now: Use,
    apps: Vec<App>,
    form: Form,
    card: Layer,
    pill: Layer,
    bubble: Layer,
}

fn tint(part: f32) -> Rgb {
    match part {
        p if p >= HIGH => (1.0, 0.27, 0.23),
        p if p >= 0.72 => (1.0, 0.62, 0.04),
        _ => (0.19, 0.82, 0.35),
    }
}

/// Sizes read best with one digit after the point, and small ones in MB.
fn size(gb: f32) -> String {
    if gb < 0.95 { format!("{:.0} MB", gb * 1024.0) } else { format!("{gb:.1} GB") }
}

impl Memory {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape, now: Use) -> Result<Self> {
        let me = Self {
            wide_card: W,
            now, apps: vec![], form: Form::Hidden,
            card: ui.layer((W, TALL), |_| Ok(()))?,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            bubble: ui.layer((BALL, PILL), |_| Ok(()))?,
        };
        me.bubble.visual.SetOffset(ui.v3(((PILL - BALL) / 2.0, 0.0)))?;
        for (layer, w) in [(&me.card, W), (&me.pill, COMPACT)] {
            layer.visual.SetOffset(ui.v3((left(w), 0.0)))?;
            main.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        me.draw(ui)?;
        Ok(me)
    }

    pub fn set(&mut self, ui: &Ui, now: Use) -> Result<()> {
        let same = (self.now.part() * 100.0).round() == (now.part() * 100.0).round();
        self.now = now;
        // Nobody sees a tenth of a percent on the small ring.
        if same && self.form != Form::Expanded { Ok(()) } else { self.draw(ui) }
    }

    pub fn list(&mut self, ui: &Ui, apps: Vec<App>) -> Result<()> {
        self.apps = apps;
        self.draw(ui)
    }

    fn draw(&self, ui: &Ui) -> Result<()> {
        let part = self.now.part();
        let tint = tint(part);
        let number = format!("{:.0}", part * 100.0);
        let small = (PILL / 2.0, PILL / 2.0);
        match self.form {
            Form::Hidden | Form::Bar(_) | Form::Wings(..) | Form::Step => self.bubble.redraw(ui, |c| {
                c.arc(small, 12.5, 2.4, 1.0, &c.color(tint, 0.25)?)?;
                c.arc(small, 12.5, 2.4, part, &c.color(tint, 1.0)?)?;
                tinted(c, &icons::MEMORY, small, 15.0, crate::theme::ink(), 0.95)?;
                let area = (PILL - 3.0, 0.0, BALL - PILL - 2.0, PILL);
                c.text.draw(c.dc, &format!("{number}%"), style(13.0, 650.0, Align::Center), area, &c.white(1.0)?)
            }),
            Form::Compact => self.pill.redraw(ui, |c| {
                c.arc((small.0 + 1.0, small.1), 8.5, 2.8, 1.0, &c.color(tint, 0.25)?)?;
                c.arc((small.0 + 1.0, small.1), 8.5, 2.8, part, &c.color(tint, 1.0)?)?;
                c.text.draw(c.dc, tr("Memory"), style(14.0, 600.0, Align::Left), (PILL + 2.0, 0.0, 90.0, PILL), &c.white(1.0)?)?;
                let area = (COMPACT - 74.0, 0.0, 60.0, PILL);
                c.text.draw(c.dc, &format!("{number}%"), style(14.0, 600.0, Align::Right), area, &c.color(tint, 1.0)?)
            }),
            Form::Expanded => self.card.redraw(ui, |c| {
                c.arc(MIDDLE, RING, 6.0, 1.0, &c.color(tint, 0.2)?)?;
                c.arc(MIDDLE, RING, 6.0, part, &c.color(tint, 1.0)?)?;
                let area = (MIDDLE.0 - RING, MIDDLE.1 - 12.0, RING * 2.0, 24.0);
                c.text.draw(c.dc, &format!("{number}%"), style(17.0, 680.0, Align::Center), area, &c.white(1.0)?)?;
                let under = |y: f32| (PAD - 12.0, MIDDLE.1 + RING + y, RING * 2.0 + 28.0, 16.0);
                c.text.draw(c.dc, tr("Memory"), style(12.5, 650.0, Align::Center), under(8.0), &c.white(0.95)?)?;
                let (used, total) = (format!("{:.1}", self.now.used), format!("{:.0}", self.now.total));
                let sum = fill(tr("{used} of {total} GB"), &[("used", &used), ("total", &total)]);
                c.text.draw(c.dc, &sum, style(11.5, 540.0, Align::Center), under(24.0), &c.white(0.55)?)?;
                self.draw_apps(ui, c, tint)
            }),
        }
    }

    fn draw_apps(&self, ui: &Ui, c: &Canvas, tint: Rgb) -> Result<()> {
        let most = self.apps.first().map_or(1.0, |a| a.used).max(0.01);
        for (i, app) in self.apps.iter().take(ROWS).enumerate() {
            let y = LIST_Y + (i as f32 + 0.5) * ROW;
            if let Some(icon) = &app.icon {
                ui.gpu.rounded(c.dc, &icon.pixels, icon.side, (LIST_X + ICON / 2.0, y), ICON, 4.0)?;
            } else {
                // It has none, so its first letter has to do.
                let area = (LIST_X, y - ICON / 2.0, ICON, ICON);
                c.card(area, 5.0, &c.white(0.14)?);
                let letter: String = app.name.chars().take(1).flat_map(char::to_uppercase).collect();
                c.text.draw(c.dc, &letter, style(11.0, 650.0, Align::Center), area, &c.white(0.8)?)?;
            }
            let x = LIST_X + ICON + 9.0;
            let end = self.wide_card - PAD;
            c.text.draw(c.dc, &app.name, style(13.5, 540.0, Align::Left), (x, y - 10.0, 128.0, 20.0), &c.white(0.95)?)?;
            let (from, long) = (x + 138.0, end - 62.0 - x - 138.0);
            c.pill((from, y - 2.5, long, 5.0), &c.white(0.14)?);
            c.pill((from, y - 2.5, (long * app.used / most).max(5.0), 5.0), &c.color(tint, 0.95)?);
            c.text.draw(c.dc, &size(app.used), style(12.5, 560.0, Align::Right), (end - 60.0, y - 10.0, 60.0, 20.0), &c.white(0.6)?)?;
        }
        if self.apps.is_empty() {
            let area = (LIST_X, 0.0, self.wide_card - PAD - LIST_X, TALL);
            c.text.draw(c.dc, tr("Looking at your apps\u{2026}"), style(13.5, 500.0, Align::Left), area, &c.white(0.45)?)?;
        }
        Ok(())
    }
}

impl Activity for Memory {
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

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn ball(&self) -> f32 {
        BALL
    }

    fn pointer(&mut self, _: &Ui, _: Pointer, _: f32, _: f32) -> Result<bool> {
        Ok(false)
    }

    /// The task manager, where something can be done about it.
    fn open(&self) {
        crate::launch::settings(Place::Tasks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        assert_eq!((size(0.5), size(3.46)), ("512 MB".to_string(), "3.5 GB".to_string()));
    }
}
