//! The mark of each AI tool, which moves while the tool works. The
//! compositor runs the motion, so it costs this process nothing.

use super::parts::tinted;
use crate::render::icons;
use crate::shape::Shape;
use crate::ui::{ms, Canvas, Layer, Ui};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::{AnimationDelayBehavior, AnimationIterationBehavior, CompositionObject, ContainerVisual};

const CORAL: (f32, f32, f32) = (0.85, 0.47, 0.34);
const SKY: (f32, f32, f32) = (0.24, 0.55, 1.0);
const MINT: (f32, f32, f32) = (0.35, 0.78, 0.62);
const VIOLET: (f32, f32, f32) = (0.62, 0.48, 0.95);
/// What lies over the blue of the arch: middle and radius on the grid of the
/// icon, and the colour.
const GLOWS: [((f32, f32), f32, (f32, f32, f32)); 3] = [
    ((5.6, 6.0), 7.0, (0.25, 0.75, 0.38)),
    ((15.2, 2.6), 8.6, (1.0, 0.27, 0.22)),
    ((8.6, 0.8), 5.6, (1.0, 0.80, 0.12)),
];

/// Draws the mark of a tool.
pub fn draw(c: &Canvas, tool: usize, at: (f32, f32), size: f32, alpha: f32) -> Result<()> {
    let icon = match tool {
        0 => &icons::SPARK,
        1 => &icons::KNOT,
        2 => &icons::ARCH,
        4 => &icons::PROMPT,
        5 => &icons::BOLT,
        _ => &icons::FRAME,
    };
    tinted(c, icon, at, size, tint(tool), alpha)?;
    if tool == 2 {
        for (middle, radius, tint) in GLOWS {
            let corner = (at.0 - size / 2.0, at.1 - size / 2.0, size);
            let ink = c.glow(middle, radius, tint, alpha)?;
            icons::draw(c.dc, icon, corner, &ink)?;
        }
    }
    Ok(())
}

/// Turns something round and round, once in `time` milliseconds.
pub fn spin(ui: &Ui, on: &CompositionObject, time: u64) -> Result<()> {
    let a = ui.c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, 0.0)?;
    a.InsertKeyFrameWithEasingFunction(1.0, 360.0, &ui.c.CreateLinearEasingFunction()?)?;
    a.SetDuration(ms(time))?;
    a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    on.StartAnimation(&"RotationAngleInDegrees".into(), &a)
}

/// The colour that stands for a tool.
pub fn tint(tool: usize) -> (f32, f32, f32) {
    match tool { 0 => CORAL, 2 => SKY, 4 => MINT, 5 => VIOLET, _ => crate::theme::ink() }
}

pub struct Mascot {
    root: ContainerVisual,
    pub layer: Layer,
    tool: usize,
    size: f32,
    moving: bool,
}

impl Mascot {
    pub fn new(ui: &Ui, main: &Shape, tool: usize, size: f32) -> Result<Self> {
        // Room for the blur while it fades.
        let (mark, size) = (size, size * 1.5);
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2((size, size)))?;
        root.SetCenterPoint(ui.v3((size / 2.0, size / 2.0)))?;
        let layer = ui.still((size, size), move |c| draw(c, tool, (size / 2.0, size / 2.0), mark, 1.0))?;
        root.Children()?.InsertAtTop(&layer.visual)?;
        main.content.Children()?.InsertAtTop(&root)?;
        Ok(Self { root, layer, tool, size, moving: false })
    }

    pub fn place(&self, ui: &Ui, (x, y): (f32, f32)) -> Result<()> {
        self.root.SetOffset(ui.v3((x - self.size / 2.0, y - self.size / 2.0)))
    }

    pub fn dim(&self, dim: bool) -> Result<()> {
        self.root.SetOpacity(if dim { 0.5 } else { 1.0 })
    }

    /// Makes way for a tick after `wait` milliseconds.
    pub fn leave(&mut self, ui: &Ui, wait: u64) -> Result<()> {
        self.work(ui, false)?;
        let time = ms(if ui.motion { 240 } else { 1 });
        let a = ui.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrame(1.0, 0.0)?;
        a.SetDuration(time)?;
        a.SetDelayTime(ms(wait))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        self.root.StartAnimation(&"Opacity".into(), &a)?;
        let b = ui.c.CreateVector3KeyFrameAnimation()?;
        b.InsertKeyFrame(0.0, Vector3 { x: 1.0, y: 1.0, z: 1.0 })?;
        b.InsertKeyFrame(1.0, Vector3 { x: 0.3, y: 0.3, z: 1.0 })?;
        b.SetDuration(time)?;
        b.SetDelayTime(ms(wait))?;
        b.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        self.root.StartAnimation(&"Scale".into(), &b)
    }

    /// Starts or stops the motion.
    pub fn work(&mut self, ui: &Ui, on: bool) -> Result<()> {
        let on = on && ui.motion;
        if on == self.moving {
            return Ok(());
        }
        self.moving = on;
        if !on {
            self.root.StopAnimation(&"RotationAngleInDegrees".into())?;
            self.root.StopAnimation(&"Scale".into())?;
            self.root.SetRotationAngleInDegrees(0.0)?;
            return self.root.SetScale(Vector3 { x: 1.0, y: 1.0, z: 1.0 });
        }
        // The spark flares up and shrinks; the knot mostly turns. The arch and
        // the frame have an up and a down, so they only breathe.
        let (turn, beat, low) = match self.tool { 0 => (9000, 1300, 0.55), 1 => (4200, 2100, 0.86), _ => (0, 1500, 0.68) };
        if turn > 0 {
            spin(ui, &self.root.cast()?, turn)?;
        }
        let b = ui.c.CreateVector3KeyFrameAnimation()?;
        for (at, zoom) in [(0.0, 1.0), (0.5, low), (1.0, 1.0)] {
            b.InsertKeyFrame(at, Vector3 { x: zoom, y: zoom, z: 1.0 })?;
        }
        b.SetDuration(ms(beat))?;
        b.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.root.StartAnimation(&"Scale".into(), &b)
    }
}
