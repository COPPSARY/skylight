//! How things move and are drawn. The spring is the one of Skylight's island, so
//! that both move alike. The compositor runs all of it.

use crate::render::text::Text;
use crate::render::{blur, Canvas, Gpu};
use std::cell::OnceCell;
use std::time::Duration;
use windows::core::{Interface, Param, Result, HSTRING};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IReference, TimeSpan};
use windows::UI::Color;
use windows::UI::Composition::*;

const PERIOD: u64 = 62;
const DAMPING: f32 = 0.76;
/// For things that answer a finger, which swing a little more.
pub const LIVELY: f32 = 0.58;
/// For what must not swing at all, such as something that swells.
pub const CALM: f32 = 1.0;

pub type Rgb = (f32, f32, f32);

pub struct Ui {
    pub c: Compositor,
    pub gpu: Gpu,
    pub text: Text,
    pub scale: f32,
    /// False when the user turned animations off in Windows.
    pub motion: bool,
    soft: CompositionEffectFactory,
}

pub fn color((r, g, b): Rgb, a: f32) -> Color {
    let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    Color { A: part(a), R: part(r), G: part(g), B: part(b) }
}

pub fn ms(v: u64) -> TimeSpan {
    Duration::from_millis(v).try_into().unwrap_or_default()
}

fn start<T: Param<CompositionObject>, A: Interface>(on: T, what: &str, a: &A) -> Result<()> {
    let on = unsafe { on.param() };
    let on = on.borrow().ok()?.clone();
    on.StartAnimation(&HSTRING::from(what), &a.cast::<CompositionAnimation>()?)
}

impl Ui {
    pub fn new(c: Compositor, scale: f32, motion: bool) -> Result<Self> {
        Ok(Self { gpu: Gpu::new(&c)?, text: Text::new(None)?, soft: blur::factory(&c)?, c, scale, motion })
    }

    pub fn px(&self, v: f32) -> f32 {
        v * self.scale
    }

    /// In whole pixels, as anything between two of them looks soft.
    pub fn v2(&self, s: (f32, f32)) -> Vector2 {
        Vector2 { x: (s.0 * self.scale).round(), y: (s.1 * self.scale).round() }
    }

    pub fn v3(&self, s: (f32, f32)) -> Vector3 {
        Vector3 { x: (s.0 * self.scale).round(), y: (s.1 * self.scale).round(), z: 0.0 }
    }

    /// A number that springs to `to`.
    pub fn spring<T: Param<CompositionObject>>(&self, on: T, what: &str, to: f32, damping: f32) -> Result<()> {
        let s = self.c.CreateSpringScalarAnimation()?;
        s.SetPeriod(ms(if self.motion { PERIOD } else { 10 }))?;
        s.SetDampingRatio(if self.motion { damping } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(to))?;
        start(on, what, &s)
    }

    /// The same in its own time, for ends that do not move alike.
    pub fn swing<T: Param<CompositionObject>>(&self, on: T, what: &str, to: f32, period: u64) -> Result<()> {
        let s = self.c.CreateSpringScalarAnimation()?;
        s.SetPeriod(ms(if self.motion { period } else { 10 }))?;
        s.SetDampingRatio(if self.motion { DAMPING } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(to))?;
        start(on, what, &s)
    }

    pub fn glide<T: Param<CompositionObject>>(&self, on: T, what: &str, to: f32) -> Result<()> {
        self.spring(on, what, to, DAMPING)
    }

    pub fn zoom<T: Param<CompositionObject>>(&self, on: T, to: f32, damping: f32) -> Result<()> {
        let s = self.c.CreateSpringVector3Animation()?;
        s.SetPeriod(ms(if self.motion { PERIOD } else { 10 }))?;
        s.SetDampingRatio(if self.motion { damping } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(Vector3 { x: to, y: to, z: 1.0 }))?;
        start(on, "Scale", &s)
    }

    /// Eases a number to `to` over `time` milliseconds.
    pub fn ease<T: Param<CompositionObject>>(&self, on: T, what: &str, to: f32, time: u64) -> Result<()> {
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(ms(if self.motion { time } else { 1 }))?;
        start(on, what, &a)
    }

    /// Comes up out of its centre a moment later, so that things follow each other.
    pub fn rise(&self, on: &ContainerVisual, after: u64) -> Result<()> {
        let after = ms(if self.motion { after } else { 0 });
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, 1.0)?;
        a.SetDuration(ms(if self.motion { 110 } else { 1 }))?;
        a.SetDelayTime(after)?;
        start(on, "Opacity", &a)?;
        let s = self.c.CreateSpringVector3Animation()?;
        s.SetPeriod(ms(if self.motion { PERIOD } else { 10 }))?;
        s.SetDampingRatio(if self.motion { 0.74 } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(Vector3 { x: 1.0, y: 1.0, z: 1.0 }))?;
        s.SetDelayTime(after)?;
        start(on, "Scale", &s)
    }

    /// Fades in a moment later and comes up to `y` pixels, so that rows follow each other.
    pub fn enter(&self, on: &SpriteVisual, y: f32, after: u64) -> Result<()> {
        if !self.motion {
            return self.ease(on, "Opacity", 1.0, 1);
        }
        on.SetOffset(Vector3 { y: y + self.px(10.0).round(), ..on.Offset()? })?;
        for (what, to, time) in [("Opacity", 1.0, 180), ("Offset.Y", y, 260)] {
            let a = self.c.CreateScalarKeyFrameAnimation()?;
            let v = |x, y| Vector2 { x, y };
            a.InsertKeyFrameWithEasingFunction(1.0, to, &self.c.CreateCubicBezierEasingFunction(v(0.2, 0.7), v(0.3, 1.0))?)?;
            a.SetDuration(ms(time))?;
            a.SetDelayTime(ms(after))?;
            start(on, what, &a)?;
        }
        Ok(())
    }

    /// Turns around its middle for as long as it is there.
    pub fn spin(&self, on: &ShapeVisual) -> Result<()> {
        if !self.motion {
            return Ok(());
        }
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        let straight = self.c.CreateLinearEasingFunction()?;
        a.InsertKeyFrameWithEasingFunction(0.0, 0.0, &straight)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 360.0, &straight)?;
        a.SetDuration(ms(900))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        start(on, "RotationAngleInDegrees", &a)
    }

    /// Goes through `steps` of when (0 to 1), where, and how it gets there.
    pub fn play<T: Param<CompositionObject>>(&self, on: T, what: &str, steps: &[(f32, f32, Way)], time: u64, times: i32) -> Result<()> {
        if !self.motion {
            return Ok(());
        }
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        for (at, to, way) in steps {
            let (p, q) = match way {
                Way::Out => ((0.12, 0.62), (0.42, 1.0)),
                Way::In => ((0.58, 0.0), (0.88, 0.38)),
                Way::Both => ((0.42, 0.0), (0.58, 1.0)),
            };
            let v = |p: (f32, f32)| Vector2 { x: p.0, y: p.1 };
            a.InsertKeyFrameWithEasingFunction(*at, *to, &self.c.CreateCubicBezierEasingFunction(v(p), v(q))?)?;
        }
        a.SetDuration(ms(time))?;
        a.SetIterationCount(times)?;
        start(on, what, &a)
    }

    /// Goes in straight lines through all of these, each with when it is there from 0 to 1.
    pub fn trace<T: Param<CompositionObject>>(&self, on: T, what: &str, all: &[(f32, f32)], time: u64) -> Result<()> {
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        let straight = self.c.CreateLinearEasingFunction()?;
        for (at, to) in all {
            a.InsertKeyFrameWithEasingFunction(*at, *to, &straight)?;
        }
        a.SetDuration(ms(time.max(1)))?;
        start(on, what, &a)
    }

    /// Keeps a property at what `text` works out to from the sets it names.
    pub fn follow<T: Param<CompositionObject>>(&self, on: T, what: &str, text: &str, sets: &[(&str, &CompositionPropertySet)]) -> Result<()> {
        let e = self.c.CreateExpressionAnimationWithExpression(&HSTRING::from(text))?;
        for (name, set) in sets {
            e.SetReferenceParameter(&HSTRING::from(*name), *set)?;
        }
        start(on, what, &e)
    }

    pub fn set(&self, all: &[(&str, f32)]) -> Result<CompositionPropertySet> {
        let set = self.c.CreatePropertySet()?;
        for (name, v) in all {
            set.InsertScalar(&HSTRING::from(*name), *v)?;
        }
        Ok(set)
    }

    pub fn draw(&self, size: (f32, f32), draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<CompositionDrawingSurface> {
        self.gpu.surface(size, self.scale, |dc| draw(&Canvas { dc }))
    }

    /// A hidden layer of `size` in DIPs with something drawn on it.
    pub fn layer(&self, size: (f32, f32), draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<Layer> {
        let mut layer = self.blank(size)?;
        layer.redraw(self, size, draw)?;
        Ok(layer)
    }

    /// The same with nothing on it yet, which costs next to nothing.
    pub fn blank(&self, size: (f32, f32)) -> Result<Layer> {
        let brush = self.c.CreateSurfaceBrush()?;
        let visual = self.c.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        visual.SetOpacity(0.0)?;
        Ok(Layer { visual, drawn: None, both: None, brush, soft: OnceCell::new(), size })
    }
}

#[derive(Clone, Copy)]
pub enum Way {
    /// Quick at first.
    Out,
    /// Quick at the end.
    In,
    Both,
}

/// Something drawn that comes and goes out of a blur.
pub struct Layer {
    pub visual: SpriteVisual,
    /// What is drawn on it.
    drawn: Option<CompositionDrawingSurface>,
    /// What it showed before and what it shows now, once one became the other.
    both: Option<[SpriteVisual; 2]>,
    brush: CompositionSurfaceBrush,
    /// Only made for one that comes out of a blur.
    soft: OnceCell<CompositionEffectBrush>,
    pub size: (f32, f32),
}

fn whole(ui: &Ui, size: (f32, f32)) -> Vector2 {
    Vector2 { x: (size.0 * ui.scale).ceil(), y: (size.1 * ui.scale).ceil() }
}

impl Layer {
    pub fn redraw(&mut self, ui: &Ui, size: (f32, f32), draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        let new = ui.draw(size, draw)?;
        self.part()?;
        self.fit(ui, size)?;
        self.brush.SetSurface(&new)?;
        self.drawn = Some(new);
        Ok(())
    }

    /// Exactly as many pixels as are drawn, or it would be stretched.
    fn fit(&mut self, ui: &Ui, size: (f32, f32)) -> Result<()> {
        self.size = size;
        self.visual.SetSize(whole(ui, size))?;
        self.visual.SetCenterPoint(ui.v3((size.0 / 2.0, size.1 / 2.0)))
    }

    fn part(&mut self) -> Result<()> {
        let all = self.visual.Children()?;
        self.both.take().into_iter().flatten().try_for_each(|v| all.Remove(&v))
    }

    /// Draws something new, which fades in while what was there fades out.
    pub fn melt(&mut self, ui: &Ui, size: (f32, f32), draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        let Some(old) = self.drawn.take().filter(|_| ui.motion) else { return self.redraw(ui, size, draw) };
        let (new, was) = (ui.draw(size, draw)?, self.size);
        self.part()?;
        self.fit(ui, size)?;
        self.brush.SetSurface(None::<&ICompositionSurface>)?;
        let one = |on: &CompositionDrawingSurface, of: (f32, f32), from: f32| -> Result<SpriteVisual> {
            let v = ui.c.CreateSpriteVisual()?;
            v.SetSize(whole(ui, of))?;
            // Both have their middle at the same place.
            v.SetOffset(ui.v3(((size.0 - of.0) / 2.0, (size.1 - of.1) / 2.0)))?;
            v.SetBrush(&ui.c.CreateSurfaceBrushWithSurface(on)?)?;
            v.SetOpacity(from)?;
            self.visual.Children()?.InsertAtBottom(&v)?;
            Ok(v)
        };
        let both = [one(&old, was, 1.0)?, one(&new, size, 0.0)?];
        ui.ease(&both[0], "Opacity", 0.0, 150)?;
        ui.ease(&both[1], "Opacity", 1.0, 220)?;
        (self.both, self.drawn) = (Some(both), Some(new));
        Ok(())
    }

    /// Comes or goes without a blur, for one that takes the place of another.
    pub fn fade(&self, ui: &Ui, on: bool, time: u64) -> Result<()> {
        self.visual.SetBrush(&self.brush)?;
        ui.ease(&self.visual, "Opacity", on as u8 as f32, time)
    }

    pub fn show(&self, ui: &Ui, on: bool) -> Result<()> {
        let (opacity, soft, zoom, time) = if on { (1.0, 0.0, 1.0, 180) } else { (0.0, 8.0, 0.85, 130) };
        let blurred = match self.soft.get() {
            Some(s) => s,
            None => {
                let s = blur::brush(&ui.soft, &self.brush)?;
                s.Properties()?.InsertScalar(&blur::AMOUNT.into(), 10.0 * ui.scale)?;
                self.soft.get_or_init(|| s)
            }
        };
        self.visual.SetBrush(blurred)?;
        ui.ease(&self.visual, "Opacity", opacity, time)?;
        ui.ease(&blurred.Properties()?, blur::AMOUNT, soft * ui.scale, time)?;
        ui.zoom(&self.visual, zoom, DAMPING)
    }
}
