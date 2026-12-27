//! The full lyrics: lines that glide with the song.

use crate::render::text::{style, Align, Style};
use crate::sources::lyrics::Line;
use crate::ui::{ms, Canvas, Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::*;

const TEXT: Style = style(19.0, 680.0, Align::Left);
/// Room for the blur beside the first letters.
const EDGE: f32 = 8.0;
const GAP: f32 = 14.0;
/// Free space above the first and below the last line, where lines fade.
const ENDS: f32 = 26.0;
/// The current line rests this far down the view.
const REST: f32 = 0.3;
/// Browsing ends this long after the last scroll.
const BROWSE: Duration = Duration::from_secs(3);
/// Lines this close to the view are kept drawn.
const NEAR: f32 = 80.0;

struct Row {
    text: String,
    y: f32,
    h: f32,
    drawn: Option<(ContainerVisual, Layer)>,
    /// Drawn in the song's colour, as the line being sung.
    lit: bool,
}

pub struct Sheet {
    root: ContainerVisual,
    roll: ContainerVisual,
    rows: Vec<Row>,
    width: f32,
    high: f32,
    total: f32,
    now: Option<usize>,
    /// How far the lines are rolled up.
    from: f32,
    browsing: Option<Instant>,
    accent: (f32, f32, f32),
}

fn write(c: &Canvas, text: &str, width: f32, high: f32, ink: (f32, f32, f32)) -> Result<()> {
    c.text.wrap(c.dc, text, TEXT, (EDGE, 0.0, width, high + 1.0), &c.color(ink, 1.0)?)
}

/// How far to roll so that a line at `y` rests well, without empty ends.
fn target(y: f32, total: f32, high: f32) -> f32 {
    (y - high * REST).clamp(0.0, (total - high).max(0.0))
}

impl Sheet {
    /// `at` is the top left on the canvas.
    pub fn new(ui: &Ui, put: &VisualCollection, at: (f32, f32), width: f32) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetOffset(ui.v3((at.0 - EDGE, at.1)))?;
        root.SetOpacity(0.0)?;
        root.SetClip(&ui.c.CreateInsetClip()?)?;
        let roll = ui.c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&roll)?;
        put.InsertAtTop(&root)?;
        Ok(Self { root, roll, rows: vec![], width, high: 0.0, total: 0.0, now: None, from: 0.0, browsing: None, accent: crate::theme::ink() })
    }

    /// Moves to another column. The lines have to be filled in again.
    pub fn place(&mut self, ui: &Ui, at: (f32, f32), width: f32) -> Result<()> {
        self.root.SetOffset(ui.v3((at.0 - EDGE, at.1)))?;
        self.width = width;
        self.clear()
    }

    /// Replaces the lines and gives the height they need.
    pub fn fill(&mut self, ui: &Ui, lines: &[Line]) -> Result<f32> {
        self.clear()?;
        let mut y = ENDS;
        for line in lines {
            // Silence between verses.
            let text = if line.text.is_empty() { "\u{2022} \u{2022} \u{2022}" } else { &line.text };
            let h = ui.text.height(text, TEXT, self.width)?.ceil();
            self.rows.push(Row { text: text.into(), y, h, drawn: None, lit: false });
            y += h + GAP;
        }
        self.total = y - GAP + ENDS;
        Ok(self.total)
    }

    /// Forgets everything drawn, to free its memory.
    pub fn clear(&mut self) -> Result<()> {
        self.roll.Children()?.RemoveAll()?;
        self.rows.clear();
        (self.now, self.from, self.browsing) = (None, 0.0, None);
        Ok(())
    }

    /// The colour of the line being sung. Set before `open`.
    pub fn tint(&mut self, accent: (f32, f32, f32)) {
        self.accent = accent;
    }

    /// Draws the lines there are again, in the ink of now.
    pub fn repaint(&self, ui: &Ui) -> Result<()> {
        for row in &self.rows {
            if let Some((_, layer)) = &row.drawn {
                let ink = if row.lit { self.accent } else { crate::theme::ink() };
                layer.redraw(ui, |c| write(c, &row.text, self.width, row.h, ink))?;
            }
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn show(&self, ui: &Ui, on: bool) -> Result<()> {
        ui.ease(&self.root, "Opacity", if on { 1.0 } else { 0.0 }, if on { 380 } else { 140 })
    }

    /// Sets the height of the view and goes to line `now` at once.
    pub fn open(&mut self, ui: &Ui, high: f32, now: Option<usize>) -> Result<()> {
        self.high = high;
        self.root.SetSize(ui.v2((self.width + EDGE * 2.0, high)))?;
        self.browsing = None;
        self.now = now;
        // Lines drawn for another height would fade in the wrong place.
        self.roll.Children()?.RemoveAll()?;
        self.rows.iter_mut().for_each(|r| r.drawn = None);
        self.from = self.rest();
        self.jump(ui, self.from)?;
        self.draw(ui, self.from)?;
        self.light(ui, 1)
    }

    fn rest(&self) -> f32 {
        self.now.and_then(|i| self.rows.get(i)).map_or(0.0, |r| target(r.y, self.total, self.high))
    }

    /// Lights line `now` and glides to it, unless the user is reading elsewhere.
    pub fn follow(&mut self, ui: &Ui, now: Option<usize>) -> Result<()> {
        let back = self.browsing.is_some_and(|b| b.elapsed() >= BROWSE);
        if now == self.now && !back {
            return Ok(());
        }
        self.now = now;
        if back {
            self.browsing = None;
        }
        if self.browsing.is_none() {
            self.glide(ui, self.rest(), 520)?;
        }
        self.light(ui, 380)
    }

    /// Ends browsing, after a line was picked. The next `follow` glides there.
    pub fn picked(&mut self) {
        self.browsing = None;
        self.now = None;
    }

    pub fn browse(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let to = (self.from + by).clamp(0.0, (self.total - self.high).max(0.0));
        if to == self.from {
            return Ok(false);
        }
        let first = self.browsing.replace(Instant::now()).is_none();
        self.glide(ui, to, 130)?;
        self.light(ui, if first { 200 } else { 1 })?;
        Ok(true)
    }

    /// Line at `y` in the view.
    pub fn line_at(&self, y: f32) -> Option<usize> {
        let y = (0.0..self.high).contains(&y).then_some(y + self.from)?;
        self.rows.iter().position(|r| y >= r.y - GAP / 2.0 && y < r.y + r.h + GAP / 2.0)
    }

    /// Shrinks a line for a moment.
    pub fn press(&self, ui: &Ui, line: usize) -> Result<()> {
        match self.rows.get(line).and_then(|r| r.drawn.as_ref()) {
            Some((holder, _)) => super::touch::pop(ui, &holder.cast()?, 0.97),
            None => Ok(()),
        }
    }

    fn jump(&self, ui: &Ui, to: f32) -> Result<()> {
        self.roll.StopAnimation(&"Offset.Y".into())?;
        self.roll.SetOffset(ui.v3((0.0, -to)))
    }

    fn glide(&mut self, ui: &Ui, to: f32, time: u64) -> Result<()> {
        let far = to - self.from;
        if far.abs() > self.high {
            // A seek: come in from nearby instead of racing past everything.
            self.from = to - 90.0 * far.signum();
            self.jump(ui, self.from)?;
        }
        self.draw(ui, to)?;
        self.from = to;
        if !ui.motion {
            return self.jump(ui, to);
        }
        let a = ui.c.CreateScalarKeyFrameAnimation()?;
        let ease = ui.c.CreateCubicBezierEasingFunction(Vector2 { x: 0.3, y: 0.0 }, Vector2 { x: 0.15, y: 1.0 })?;
        a.InsertKeyFrameWithEasingFunction(1.0, -to * ui.scale, &ease)?;
        a.SetDuration(ms(time))?;
        self.roll.StartAnimation(&"Offset.Y".into(), &a)
    }

    /// Draws the lines seen on the way to `to` and drops all others.
    fn draw(&mut self, ui: &Ui, to: f32) -> Result<()> {
        let (top, end) = (self.from.min(to) - NEAR, self.from.max(to) + self.high + NEAR);
        for i in 0..self.rows.len() {
            let row = &self.rows[i];
            let near = row.y + row.h > top && row.y < end;
            if near == row.drawn.is_some() {
                continue;
            }
            if !near {
                if let Some((holder, _)) = self.rows[i].drawn.take() {
                    self.roll.Children()?.Remove(&holder)?;
                }
                continue;
            }
            let size = (self.width + EDGE * 2.0, row.h);
            let lit = self.now == Some(i);
            let ink = if lit { self.accent } else { crate::theme::ink() };
            let layer = ui.layer(size, |c| write(c, &row.text, self.width, row.h, ink))?;
            // Lines grow from their first letters.
            layer.visual.SetCenterPoint(ui.v3((EDGE, row.h / 2.0)))?;
            let holder = ui.c.CreateContainerVisual()?;
            holder.SetSize(ui.v2(size))?;
            holder.SetCenterPoint(ui.v3((EDGE, row.h / 2.0)))?;
            holder.SetOffset(ui.v3((0.0, row.y)))?;
            holder.Children()?.InsertAtTop(&layer.visual)?;
            let fade = ui.c.CreateExpressionAnimationWithExpression(
                &"Clamp((roll.Offset.Y + y) / f, 0, 1) * Clamp((high - roll.Offset.Y - y - h) / f, 0, 1)".into(),
            )?;
            fade.SetReferenceParameter(&"roll".into(), &self.roll)?;
            for (name, v) in [("y", row.y), ("h", row.h), ("high", self.high), ("f", ENDS - 2.0)] {
                fade.SetScalarParameter(&name.into(), v * ui.scale)?;
            }
            holder.StartAnimation(&"Opacity".into(), &fade)?;
            self.roll.Children()?.InsertAtTop(&holder)?;
            let (opacity, blur, zoom) = self.look(i);
            layer.look(ui, opacity, blur, zoom, 1)?;
            self.rows[i].drawn = Some((holder, layer));
            self.rows[i].lit = lit;
        }
        Ok(())
    }

    /// Opacity, blur and size of a line.
    fn look(&self, i: usize) -> (f32, f32, f32) {
        if self.now == Some(i) {
            return (1.0, 0.0, 1.0);
        }
        if self.browsing.is_some() {
            return (0.6, 0.0, 0.95);
        }
        let far = self.now.map_or(i, |n| n.abs_diff(i)) as f32;
        (0.42, (far * 0.35).min(1.4), 0.95)
    }

    fn light(&mut self, ui: &Ui, time: u64) -> Result<()> {
        for i in 0..self.rows.len() {
            let (opacity, blur, zoom) = self.look(i);
            let (lit, accent, width) = (self.now == Some(i), self.accent, self.width);
            let row = &mut self.rows[i];
            let Some((_, layer)) = &row.drawn else { continue };
            if row.lit != lit {
                let ink = if lit { accent } else { crate::theme::ink() };
                layer.redraw(ui, |c| write(c, &row.text, width, row.h, ink))?;
                row.lit = lit;
            }
            layer.look(ui, opacity, blur, zoom, time)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_line_rests_without_empty_ends() {
        // Near the start and the end the sheet stops at its edge.
        assert_eq!(target(20.0, 2000.0, 600.0), 0.0);
        assert_eq!(target(1000.0, 2000.0, 600.0), 820.0);
        assert_eq!(target(1950.0, 2000.0, 600.0), 1400.0);
        // Everything fits, so nothing moves.
        assert_eq!(target(300.0, 500.0, 600.0), 0.0);
    }
}
