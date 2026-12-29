//! Switches and sliders that move by themselves, in the settings and on the cards of
//! plugins.

use super::held::{Lens, Stage};
use super::parts::color;
use crate::ui::Ui;
use std::cell::RefCell;
use windows::core::Result;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

type Rgb = (f32, f32, f32);
pub const GREEN: Rgb = (0.19, 0.82, 0.35);
pub const BLUE: Rgb = (0.04, 0.52, 1.0);
/// Size of a switch.
pub const SWITCH: (f32, f32) = (46.0, 26.0);
/// A knob is a pill, wider than it is high.
const KNOB: (f32, f32) = (24.0, 21.0);
pub const PILL: (f32, f32) = (26.0, 18.0);
pub const TRACK: f32 = 6.0;

/// A plain shape with round ends.
struct Blob {
    visual: ShapeVisual,
    outline: CompositionRoundedRectangleGeometry,
}

impl Blob {
    fn new(ui: &Ui, put: &ContainerVisual, size: (f32, f32), ink: Rgb) -> Result<Self> {
        let c = &ui.c;
        let outline = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&outline)?;
        shape.SetFillBrush(&c.CreateColorBrushWithColor(color(ink, 1.0))?)?;
        let visual = c.CreateShapeVisual()?;
        visual.Shapes()?.Append(&shape)?;
        put.Children()?.InsertAtTop(&visual)?;
        let me = Self { visual, outline };
        me.size(ui, size)?;
        Ok(me)
    }

    fn size(&self, ui: &Ui, size: (f32, f32)) -> Result<()> {
        let round = size.0.min(size.1) / 2.0;
        self.visual.SetSize(ui.v2(size))?;
        self.visual.SetCenterPoint(ui.v3((size.0 / 2.0, size.1 / 2.0)))?;
        self.outline.SetSize(ui.v2(size))?;
        self.outline.SetCornerRadius(ui.v2((round, round)))
    }
}

/// What a finger moves: white, and clear glass while it is held, as in Skylight
/// Control.
struct Knob {
    visual: ContainerVisual,
    white: Blob,
    glass: ShapeVisual,
    /// Where it bends what is under it while it is held, and the glass that does.
    stage: Option<Stage>,
    lens: RefCell<Option<Lens>>,
}

/// How much larger it is on both sides together while it is held.
const LIFT: f32 = 6.0;

impl Knob {
    fn new(ui: &Ui, put: &ContainerVisual, size: (f32, f32), stage: Option<&Stage>) -> Result<Self> {
        let c = &ui.c;
        let visual = c.CreateContainerVisual()?;
        visual.SetSize(ui.v2(size))?;
        visual.SetCenterPoint(ui.v3((size.0 / 2.0, size.1 / 2.0)))?;
        put.Children()?.InsertAtTop(&visual)?;
        let white = Blob::new(ui, &visual, size, (1.0, 1.0, 1.0))?;
        let brush = |stops: &[(f32, f32)], to: (f32, f32)| -> Result<CompositionLinearGradientBrush> {
            let brush = c.CreateLinearGradientBrush()?;
            brush.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
            brush.SetEndPoint(Vector2 { x: to.0, y: to.1 })?;
            for (at, alpha) in stops {
                brush.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*at, color((1.0, 1.0, 1.0), *alpha))?)?;
            }
            Ok(brush)
        };
        let shape = c.CreateSpriteShapeWithGeometry(&white.outline)?;
        shape.SetFillBrush(&brush(&[(0.0, 0.26), (0.35, 0.08), (0.75, 0.06), (1.0, 0.20)], (0.0, 1.0))?)?;
        shape.SetStrokeBrush(&brush(&crate::shape::GLINT, (1.0, 1.0))?)?;
        shape.SetStrokeThickness(ui.scale)?;
        let glass = c.CreateShapeVisual()?;
        glass.Shapes()?.Append(&shape)?;
        glass.SetSize(ui.v2(size))?;
        glass.SetOpacity(0.0)?;
        visual.Children()?.InsertAtTop(&glass)?;
        Ok(Self { visual, white, glass, stage: stage.cloned(), lens: RefCell::default() })
    }

    fn lift(&self, ui: &Ui, (w, h): (f32, f32), on: bool) -> Result<()> {
        if !ui.motion {
            return Ok(());
        }
        let more = if on { LIFT } else { 0.0 };
        ui.lively(&self.visual, "Scale", Vector3 { x: 1.0 + more / w, y: 1.0 + more / h, z: 1.0 })?;
        let (white, time) = if on { (0.0, 110) } else { (1.0, 260) };
        ui.ease(&self.white.visual, "Opacity", white, time)?;
        let most = (w + LIFT * 2.0, h + LIFT * 2.0);
        // Without that glass it is clear, and bends nothing.
        let new = self.stage.as_ref().filter(|_| on).and_then(|s| s.lens(ui, &self.visual, &self.white.outline, most, 9.0).ok().flatten());
        if new.is_none() && self.lens.borrow().is_none() {
            ui.ease(&self.glass, "Opacity", 1.0 - white, time)?;
        }
        self.lens.replace(new).map_or(Ok(()), |lens| lens.leave(ui))
    }
}

pub struct Switch {
    pub root: ContainerVisual,
    green: Blob,
    knob: Knob,
    pub on: bool,
}

impl Switch {
    pub fn new(ui: &Ui, put: &ContainerVisual, on: bool, stage: Option<&Stage>) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2(SWITCH))?;
        put.Children()?.InsertAtTop(&root)?;
        let green = Blob::new(ui, &root, SWITCH, GREEN)?;
        let knob = Knob::new(ui, &root, KNOB, stage)?;
        green.visual.SetOpacity(if on { 1.0 } else { 0.0 })?;
        knob.visual.SetOffset(ui.v3(Self::at(on)))?;
        Ok(Self { root, green, knob, on })
    }

    fn at(on: bool) -> (f32, f32) {
        let gap = (SWITCH.1 - KNOB.1) / 2.0;
        (if on { SWITCH.0 - KNOB.0 - gap } else { gap }, gap)
    }

    /// Where the knob is when it is pulled this far, and whether that is on.
    pub fn pulled(&self, by: f32) -> (f32, bool) {
        let (off, on) = (Self::at(false).0, Self::at(true).0);
        let x = (Self::at(self.on).0 + by).clamp(off, on);
        (x, x > (off + on) / 2.0)
    }

    /// The knob goes with the finger, and the colour comes with it.
    pub fn pull(&self, ui: &Ui, by: f32) -> Result<()> {
        let (off, on) = (Self::at(false).0, Self::at(true).0);
        let x = self.pulled(by).0;
        ui.ease(&self.green.visual, "Opacity", (x - off) / (on - off), 1)?;
        ui.put(&self.knob.visual, ui.v3((x, Self::at(true).1)))
    }

    pub fn lift(&self, ui: &Ui, on: bool) -> Result<()> {
        self.knob.lift(ui, KNOB, on)
    }

    pub fn turn(&mut self, ui: &Ui, on: bool) -> Result<()> {
        if self.on == on {
            return Ok(());
        }
        self.rest(ui, on)
    }

    pub fn rest(&mut self, ui: &Ui, on: bool) -> Result<()> {
        self.on = on;
        ui.ease(&self.green.visual, "Opacity", if on { 1.0 } else { 0.0 }, if ui.motion { 180 } else { 1 })?;
        ui.lively(&self.knob.visual, "Offset", ui.v3(Self::at(on)))
    }
}

/// Its track is drawn by whoever shows it.
pub struct Slider {
    pub root: ContainerVisual,
    /// Not for the colours, whose whole track says something.
    fill: Option<Blob>,
    knob: Knob,
    part: f32,
    /// Length of its track.
    long: f32,
}

impl Slider {
    pub fn new(ui: &Ui, put: &ContainerVisual, long: f32, part: f32, filled: bool, stage: Option<&Stage>) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2((long, PILL.1)))?;
        put.Children()?.InsertAtTop(&root)?;
        let fill = filled.then(|| Blob::new(ui, &root, (TRACK, TRACK), BLUE)).transpose()?;
        let knob = Knob::new(ui, &root, PILL, stage)?;
        let mut me = Self { root, fill, knob, part: -1.0, long };
        me.set(ui, part, true)?;
        Ok(me)
    }

    /// Under a finger it is exactly where that is.
    pub fn set(&mut self, ui: &Ui, part: f32, at_once: bool) -> Result<()> {
        if self.part == part {
            return Ok(());
        }
        self.part = part;
        let x = PILL.0 / 2.0 + (self.long - PILL.0) * part;
        if let Some(fill) = &self.fill {
            fill.visual.SetOffset(ui.v3((0.0, (PILL.1 - TRACK) / 2.0)))?;
            fill.size(ui, (x.max(TRACK), TRACK))?;
        }
        let at = ui.v3((x - PILL.0 / 2.0, 0.0));
        if at_once {
            return ui.put(&self.knob.visual, at);
        }
        ui.lively(&self.knob.visual, "Offset", at)
    }

    /// Another length, at which it is as full as before.
    pub fn resize(&mut self, ui: &Ui, long: f32) -> Result<()> {
        if self.long == long {
            return Ok(());
        }
        self.long = long;
        self.root.SetSize(ui.v2((long, PILL.1)))?;
        let part = std::mem::replace(&mut self.part, -1.0);
        self.set(ui, part, true)
    }

    /// How full it is with a finger at `x` from its left end.
    pub fn at(long: f32, x: f32) -> f32 {
        ((x - PILL.0 / 2.0) / (long - PILL.0).max(1.0)).clamp(0.0, 1.0)
    }

    pub fn hold(&self, ui: &Ui, on: bool) -> Result<()> {
        self.knob.lift(ui, PILL, on)
    }
}
