//! The small bar on a file of the shelf that the pointer is on: pin it, look
//! closer, take it off.

use super::parts::tinted;
use super::shelf::{Area, BLUE};
use super::touch::{run3, Bead};
use crate::render::icons;
use crate::ui::{Layer, Ui};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::ContainerVisual;

/// Width of one of the three, height of the bar, and the room at its ends.
const EACH: f32 = 25.0;
const HIGH: f32 = 28.0;
const ENDS: f32 = 1.5;
/// Side of the picture that it dims.
const SIDE: f32 = 48.0;

#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub enum Tool {
    Pin,
    Look,
    Off,
}

/// Where each of them is on the bar with this middle.
pub fn areas(middle: (f32, f32)) -> [(Tool, Area); 3] {
    let left = middle.0 - EACH * 1.5;
    let at = |i: f32| (left + EACH * i, middle.1 - HIGH / 2.0, EACH, HIGH);
    [(Tool::Pin, at(0.0)), (Tool::Look, at(1.0)), (Tool::Off, at(2.0))]
}

pub struct Tools {
    face: Layer,
    signs: Layer,
    /// Between the two.
    pub bead: Bead,
    /// What it is on: which one, its middle, whether that is pinned, and whether
    /// there is a picture to dim.
    on: Option<(u64, (f32, f32), bool, bool)>,
    drawn: Option<(bool, bool)>,
}

const SIZE: (f32, f32) = (EACH * 3.0 + ENDS * 2.0, SIDE);

impl Tools {
    /// On top of all that is in `put` so far.
    pub fn new(ui: &Ui, put: &ContainerVisual) -> Result<Self> {
        let (face, signs) = (ui.layer(SIZE, |_| Ok(()))?, ui.layer(SIZE, |_| Ok(()))?);
        let between = ui.c.CreateContainerVisual()?;
        let on = put.Children()?;
        on.InsertAtTop(&face.visual)?;
        on.InsertAtTop(&between)?;
        on.InsertAtTop(&signs.visual)?;
        Ok(Self { face, signs, bead: Bead::new(ui, &between)?, on: None, drawn: None })
    }

    pub fn show(&mut self, ui: &Ui, on: Option<(u64, (f32, f32), bool, bool)>) -> Result<()> {
        let was = std::mem::replace(&mut self.on, on);
        if was == on {
            return Ok(());
        }
        let Some((id, middle, pinned, dims)) = on else {
            for layer in [&self.face, &self.signs] {
                layer.look(ui, 0.0, 0.0, 0.9, 110)?;
            }
            return self.bead.hover(ui, None);
        };
        if self.drawn != Some((pinned, dims)) {
            self.drawn = Some((pinned, dims));
            self.draw(ui, pinned, dims)?;
        }
        if was.is_some_and(|w| (w.0, w.1) == (id, middle)) {
            return Ok(());
        }
        let home = ui.v3((middle.0 - SIZE.0 / 2.0, middle.1 - SIZE.1 / 2.0));
        for layer in [&self.face, &self.signs] {
            ui.put(&layer.visual, home)?;
            layer.look(ui, 1.0, 0.0, 1.0, 110)?;
            if ui.motion {
                let size = |v: f32| Vector3 { x: v, y: v, z: 1.0 };
                run3(ui, &layer.visual.cast()?, "Scale", &[(0.0, size(0.84)), (0.6, size(1.03)), (1.0, size(1.0))], 240)?;
            }
        }
        Ok(())
    }

    /// It is drawn again when it is needed next, as the ink changed.
    pub fn repaint(&mut self) {
        self.drawn = None;
    }

    fn draw(&self, ui: &Ui, pinned: bool, dims: bool) -> Result<()> {
        let middle = (SIZE.0 / 2.0, SIZE.1 / 2.0);
        self.face.redraw(ui, |c| {
            if dims {
                c.card((middle.0 - SIDE / 2.0, 0.0, SIDE, SIDE), 9.0, &c.color((0.0, 0.0, 0.0), 0.35)?);
            }
            let bar = (0.0, middle.1 - HIGH / 2.0, SIZE.0, HIGH);
            c.pill(bar, &c.color(crate::theme::inverse(), 0.82)?);
            c.pill(bar, &c.white(0.13)?);
            c.frame((bar.0 + 0.5, bar.1 + 0.5, bar.2 - 1.0, bar.3 - 1.0), HIGH / 2.0 - 0.5, 1.0, &c.white(0.16)?);
            Ok(())
        })?;
        self.signs.redraw(ui, |c| {
            let ink = crate::theme::ink();
            for (tool, (x, y, w, h)) in areas(middle) {
                let at = (x + w / 2.0, y + h / 2.0);
                match tool {
                    Tool::Pin if pinned => tinted(c, &icons::PIN, at, 14.0, BLUE, 1.0)?,
                    Tool::Pin => tinted(c, &icons::PIN_LINE, at, 13.5, ink, 0.95)?,
                    Tool::Look => tinted(c, &icons::EYE, at, 14.5, ink, 0.95)?,
                    Tool::Off => tinted(c, &icons::CROSS, at, 12.5, ink, 0.95)?,
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_can_be_hit_and_none_overlaps() {
        let all = areas((100.0, 50.0));
        for pair in all.windows(2) {
            assert!(pair[1].1.0 - pair[0].1.0 >= 22.0 && pair[0].1.0 + pair[0].1.2 <= pair[1].1.0 + 0.01);
        }
        let middle = all[1].1;
        assert_eq!((middle.0 + middle.2 / 2.0, middle.1 + middle.3 / 2.0), (100.0, 50.0));
    }
}
