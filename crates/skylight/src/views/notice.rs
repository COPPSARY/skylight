//! One notification, shown briefly.

use super::parts::tinted;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::{fill, tr};
use crate::launch;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::media::Art;
use crate::sources::notices::{Notice as Data, PHONE};
use crate::sources::shelf::Thumb;
use crate::ui::{Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::Result;

const PAD: f32 = 22.0;
pub const ICON: f32 = 40.0;
const TALL: f32 = 104.0;
const TEXT_X: f32 = PAD + ICON + 14.0;
const LINE: f32 = 19.0;
/// Messages this close together share one preview.
const TOGETHER: Duration = Duration::from_secs(300);

pub struct Notice {
    /// Width of the open card.
    wide_card: f32,
    data: Data,
    /// Messages in a row with the same sender, and when the last came.
    count: u32,
    at: Instant,
    lines: u32,
    card: Layer,
    bubble: Layer,
}

impl Notice {
    pub fn new(ui: &Ui, main: &Shape, data: Data) -> Result<Self> {
        let card = ui.layer((W, TALL), |_| Ok(()))?;
        card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&card.visual)?;
        let mut me = Self { wide_card: W, data, count: 1, at: Instant::now(), lines: 1, card, bubble: ui.layer((PILL, PILL), |_| Ok(()))? };
        me.draw(ui)?;
        Ok(me)
    }

    pub fn replace(&mut self, ui: &Ui, data: Data) -> Result<()> {
        // Of files it says itself how many there are.
        let same = data.id != PHONE && data.id == self.data.id && data.title == self.data.title;
        self.count = if same && self.at.elapsed() < TOGETHER { self.count + 1 } else { 1 };
        self.at = Instant::now();
        self.data = data;
        self.draw(ui)
    }

    /// Whether this is about files that a phone sent.
    pub fn sent(&self) -> bool {
        self.data.id == PHONE
    }

    /// The picture of a file is there only a little later.
    pub fn pictured(&mut self, ui: &Ui, (pixels, side): &Thumb) -> Result<()> {
        if !self.sent() || self.data.icon.is_some() {
            return Ok(());
        }
        self.data.icon = Some(Art { pixels: pixels.clone(), side: *side, accent: Default::default() });
        self.draw(ui)
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        let d = &self.data;
        let width = self.wide_card;
        let text_w = width - TEXT_X - PAD;
        let body = style(14.0, 450.0, Align::Left);
        self.lines = if d.body.is_empty() { 0 } else { ui.text.lines(&d.body, body, text_w)?.min(2) };
        let (height, lines, count) = (self.height(), self.lines, self.count);
        self.card.redraw(ui, |c| {
            let middle = (PAD + ICON / 2.0, height / 2.0);
            match &d.icon {
                Some(i) if d.round => ui.gpu.circle(c.dc, &i.pixels, i.side, middle, ICON / 2.0)?,
                Some(i) => ui.gpu.rounded(c.dc, &i.pixels, i.side, middle, ICON, 10.0)?,
                None if self.data.id == PHONE => tinted(c, &icons::PHONE, middle, 30.0, crate::theme::ink(), 0.9)?,
                None => tinted(c, &icons::BELL, middle, 28.0, crate::theme::ink(), 0.9)?,
            }
            let top = (height - 22.0 - lines as f32 * LINE) / 2.0;
            let title = style(16.0, 620.0, Align::Left);
            let more = if count > 1 { 64.0 } else { 0.0 };
            c.text.draw(c.dc, &d.title, title, (TEXT_X, top, text_w - more, 22.0), &c.white(1.0)?)?;
            if count > 1 {
                let area = (width - PAD - more, top, more, 22.0);
                c.text.draw(c.dc, &fill(tr("{count} new"), &[("count", &count)]), style(13.0, 560.0, Align::Right), area, &c.white(0.5)?)?;
            }
            let area = (TEXT_X, top + 22.0, text_w, lines as f32 * LINE);
            if lines > 0 { c.text.wrap(c.dc, &d.body, body, area, &c.white(0.65)?) } else { Ok(()) }
        })
    }

    fn height(&self) -> f32 {
        if self.lines > 1 { TALL } else { 84.0 }
    }
}

impl Activity for Notice {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, self.height()) } else { (126.0, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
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

    /// Never detaches, but every activity has one.
    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, _: &Ui, _: Pointer, _: f32, _: f32) -> Result<bool> {
        Ok(false)
    }

    fn open(&self) {
        launch::focus(&self.data.id);
    }
}
