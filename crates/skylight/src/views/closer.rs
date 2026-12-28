//! The button on a file of the shelf that the pointer is on, for a closer look and
//! all that can be done with it. A right click on the file does the same.

use super::parts::tinted;
use super::shelf::Area;
use super::touch::{run3, Bead};
use crate::render::icons;
use crate::ui::{Layer, Ui};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::ContainerVisual;

/// Side of the button, and of the picture that it dims.
const WIDE: f32 = 36.0;
const SIDE: f32 = 48.0;

/// Where it is on something with this middle.
pub fn area(middle: (f32, f32)) -> Area {
    (middle.0 - WIDE / 2.0, middle.1 - WIDE / 2.0, WIDE, WIDE)
}

pub struct Closer {
    face: Layer,
    sign: Layer,
    /// Between the two.
    pub bead: Bead,
    /// What it is on: which one, its middle, and whether there is a picture to dim.
    on: Option<(u64, (f32, f32), bool)>,
    drawn: Option<bool>,
}

impl Closer {
    /// On top of all that is in `put` so far.
    pub fn new(ui: &Ui, put: &ContainerVisual) -> Result<Self> {
        let (face, sign) = (ui.layer((SIDE, SIDE), |_| Ok(()))?, ui.layer((SIDE, SIDE), |_| Ok(()))?);
        let between = ui.c.CreateContainerVisual()?;
        let on = put.Children()?;
        on.InsertAtTop(&face.visual)?;
        on.InsertAtTop(&between)?;
        on.InsertAtTop(&sign.visual)?;
        Ok(Self { face, sign, bead: Bead::new(ui, &between)?, on: None, drawn: None })
    }

    pub fn show(&mut self, ui: &Ui, on: Option<(u64, (f32, f32), bool)>) -> Result<()> {
        let was = std::mem::replace(&mut self.on, on);
        if was == on {
            return Ok(());
        }
        let Some((id, middle, dims)) = on else {
            for layer in [&self.face, &self.sign] {
                layer.look(ui, 0.0, 0.0, 0.9, 110)?;
            }
            return self.bead.hover(ui, None);
        };
        if self.drawn.replace(dims) != Some(dims) {
            self.draw(ui, dims)?;
        }
        if was.is_some_and(|w| (w.0, w.1) == (id, middle)) {
            return Ok(());
        }
        let home = ui.v3((middle.0 - SIDE / 2.0, middle.1 - SIDE / 2.0));
        for layer in [&self.face, &self.sign] {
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

    fn draw(&self, ui: &Ui, dims: bool) -> Result<()> {
        let middle = (SIDE / 2.0, SIDE / 2.0);
        self.face.redraw(ui, |c| {
            if dims {
                c.card((0.0, 0.0, SIDE, SIDE), 9.0, &c.color((0.0, 0.0, 0.0), 0.35)?);
            }
            c.disc(middle, WIDE / 2.0, &c.color(crate::theme::inverse(), 0.82)?);
            c.disc(middle, WIDE / 2.0, &c.white(0.13)?);
            let (x, y, w, h) = area(middle);
            c.frame((x + 0.5, y + 0.5, w - 1.0, h - 1.0), WIDE / 2.0 - 0.5, 1.0, &c.white(0.16)?);
            Ok(())
        })?;
        self.sign.redraw(ui, |c| tinted(c, &icons::EYE, middle, 20.0, crate::theme::ink(), 0.95))
    }
}
