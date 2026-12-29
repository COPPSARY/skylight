//! Shared drawing and motion helpers. Every size here is in DIPs.

pub use crate::render::Canvas;
use crate::render::{blur, text::Text, Gpu};
use crate::theme::ink;
use crate::views::parts::color;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;
use windows::core::{Interface, Param, Result, HSTRING};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IReference, TimeSpan};
use windows::UI::Composition::*;

const HIDDEN_BLUR: f32 = 10.0;
const PERIOD: u64 = 62;
const DAMPING: f32 = 0.76;

pub struct Ui {
    pub c: Compositor,
    pub gpu: Gpu,
    pub text: Text,
    pub scale: f32,
    /// False when the user turned animations off in Windows.
    pub motion: bool,
    blur: CompositionEffectFactory,
    /// What is painted once, with what paints it again in other colours.
    kept: RefCell<Vec<(Weak<()>, Repaint)>>,
}

type Repaint = Box<dyn Fn(&Ui) -> Result<()>>;

/// Held by whatever owns something kept. Without it that is forgotten.
pub type Kept = Rc<()>;

impl Ui {
    pub fn new(c: Compositor, scale: f32, motion: bool, font: Option<&str>) -> Result<Self> {
        Ok(Self {
            gpu: Gpu::new(&c)?,
            text: Text::new(font)?,
            blur: blur::factory(&c)?,
            c,
            scale,
            motion,
            kept: Default::default(),
        })
    }

    pub fn v2(&self, s: (f32, f32)) -> Vector2 {
        Vector2 { x: s.0 * self.scale, y: s.1 * self.scale }
    }

    pub fn v3(&self, s: (f32, f32)) -> Vector3 {
        Vector3 { x: s.0 * self.scale, y: s.1 * self.scale, z: 0.0 }
    }

    pub fn spring<T: Param<CompositionObject>>(&self, on: T, what: &str, to: f32) -> Result<()> {
        let s = self.c.CreateSpringScalarAnimation()?;
        s.SetPeriod(ms(if self.motion { PERIOD } else { 10 }))?;
        s.SetDampingRatio(if self.motion { DAMPING } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(to))?;
        start(on, what, &s)
    }

    pub fn spring_v2<T: Param<CompositionObject>>(&self, on: T, what: &str, to: Vector2) -> Result<()> {
        let s = self.c.CreateSpringVector2Animation()?;
        s.SetPeriod(ms(if self.motion { PERIOD } else { 10 }))?;
        s.SetDampingRatio(if self.motion { DAMPING } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(to))?;
        start(on, what, &s)
    }

    pub fn spring_v3<T: Param<CompositionObject>>(&self, on: T, what: &str, to: Vector3) -> Result<()> {
        let s = self.c.CreateSpringVector3Animation()?;
        s.SetPeriod(ms(if self.motion { PERIOD } else { 10 }))?;
        s.SetDampingRatio(if self.motion { DAMPING } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(to))?;
        start(on, what, &s)
    }

    /// Puts something in its place at once. Windows ignores `SetOffset` while a
    /// spring still runs, even a stopped one, and leaves it where it was just
    /// then. Only another animation takes over from a spring.
    pub fn put<T: Param<CompositionObject>>(&self, on: T, to: Vector3) -> Result<()> {
        let a = self.c.CreateVector3KeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(ms(1))?;
        start(on, "Offset", &a)
    }

    /// The same for how large it is drawn.
    pub fn put_zoom<T: Param<CompositionObject>>(&self, on: T, to: f32) -> Result<()> {
        let a = self.c.CreateVector3KeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, Vector3 { x: to, y: to, z: 1.0 })?;
        a.SetDuration(ms(1))?;
        start(on, "Scale", &a)
    }

    /// The same for a size.
    pub fn put_size<T: Param<CompositionObject>>(&self, on: T, to: Vector2) -> Result<()> {
        let a = self.c.CreateVector2KeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(ms(1))?;
        start(on, "Size", &a)
    }

    /// For things that answer a finger, which swing a little more.
    pub fn lively<T: Param<CompositionObject>>(&self, on: T, what: &str, to: Vector3) -> Result<()> {
        let s = self.c.CreateSpringVector3Animation()?;
        s.SetPeriod(ms(if self.motion { PERIOD } else { 10 }))?;
        s.SetDampingRatio(if self.motion { 0.58 } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(to))?;
        start(on, what, &s)
    }

    /// Right behind something that moves in steps. Not for a finger: each start is
    /// from a standstill, and a mouse moves hundreds of times a second.
    pub fn near<T: Param<CompositionObject>>(&self, on: T, what: &str, to: Vector3) -> Result<()> {
        let s = self.c.CreateSpringVector3Animation()?;
        s.SetPeriod(ms(if self.motion { PERIOD * 9 / 20 } else { 10 }))?;
        s.SetDampingRatio(if self.motion { DAMPING } else { 1.0 })?;
        s.SetFinalValue(&IReference::from(to))?;
        start(on, what, &s)
    }

    /// Like `spring`, but starting with a speed, in pixels a second.
    pub fn spring_on<T: Param<CompositionObject>>(&self, on: T, what: &str, to: f32, speed: f32) -> Result<()> {
        let s = self.c.CreateSpringScalarAnimation()?;
        s.SetPeriod(ms(if self.motion { PERIOD } else { 10 }))?;
        s.SetDampingRatio(if self.motion { 0.62 } else { 1.0 })?;
        s.SetInitialVelocity(if self.motion { speed } else { 0.0 })?;
        s.SetFinalValue(&IReference::from(to))?;
        start(on, what, &s)
    }

    /// Eases a scalar to `to` over `time` milliseconds.
    pub fn ease<T: Param<CompositionObject>>(&self, on: T, what: &str, to: f32, time: u64) -> Result<()> {
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(ms(time))?;
        start(on, what, &a)
    }

    /// Paints it again whenever the ink changes, for as long as the result lives.
    pub fn keep(&self, paint: impl Fn(&Ui) -> Result<()> + 'static) -> Kept {
        let held = Rc::new(());
        let mut kept = self.kept.borrow_mut();
        kept.retain(|k| k.0.strong_count() > 0);
        kept.push((Rc::downgrade(&held), Box::new(paint)));
        held
    }

    /// Paints all that is kept again, after the ink or the icons changed.
    pub fn repaint_kept(&self) -> Result<()> {
        for (held, paint) in self.kept.borrow().iter() {
            if held.strong_count() > 0 {
                paint(self)?;
            }
        }
        Ok(())
    }

    /// A brush of the ink, which follows it.
    pub fn ink_brush(&self, alpha: f32) -> Result<(CompositionColorBrush, Kept)> {
        let brush = self.c.CreateColorBrushWithColor(color(ink(), alpha))?;
        let same = brush.clone();
        Ok((brush, self.keep(move |_| same.SetColor(color(ink(), alpha)))))
    }

    /// Like `layer`, for one that nothing else ever draws again.
    pub fn still(
        &self,
        size: (f32, f32),
        draw: impl Fn(&Canvas) -> Result<()> + 'static,
    ) -> Result<Layer> {
        let mut layer = self.layer(size, &draw)?;
        let brush = layer.brush.clone();
        layer.kept = Some(self.keep(move |ui| {
            let surface = ui.gpu.surface(size, ui.scale, |dc| draw(&Canvas { dc, text: &ui.text }))?;
            brush.SetSurface(&surface)
        }));
        Ok(layer)
    }

    /// Hidden layer of `size` with its content drawn once.
    pub fn layer(
        &self,
        size: (f32, f32),
        draw: impl FnOnce(&Canvas) -> Result<()>,
    ) -> Result<Layer> {
        let brush = self.c.CreateSurfaceBrush()?;
        let blur = blur::brush(&self.blur, &brush)?;
        blur.Properties()?.InsertScalar(&blur::AMOUNT.into(), HIDDEN_BLUR * self.scale)?;
        let visual = self.c.CreateSpriteVisual()?;
        visual.SetSize(self.v2(size))?;
        visual.SetCenterPoint(self.v3((size.0 / 2.0, size.1 / 2.0)))?;
        visual.SetBrush(&blur)?;
        visual.SetOpacity(0.0)?;
        let layer = Layer { visual, brush, blur, size, kept: None };
        layer.redraw(self, draw)?;
        Ok(layer)
    }
}

fn start<T: Param<CompositionObject>, A: Interface>(on: T, what: &str, a: &A) -> Result<()> {
    let on = unsafe { on.param() };
    let on = on.borrow().ok()?.clone();
    on.StartAnimation(&HSTRING::from(what), &a.cast::<CompositionAnimation>()?)
}

pub fn ms(v: u64) -> TimeSpan {
    Duration::from_millis(v).try_into().unwrap()
}

/// A drawn surface that can fade, blur and scale in or out.
pub struct Layer {
    pub visual: SpriteVisual,
    brush: CompositionSurfaceBrush,
    blur: CompositionEffectBrush,
    size: (f32, f32),
    kept: Option<Kept>,
}

impl Layer {
    /// Changes the size. What was drawn has to be drawn again.
    pub fn resize(&mut self, ui: &Ui, size: (f32, f32)) -> Result<()> {
        self.size = size;
        self.visual.SetSize(ui.v2(size))?;
        self.visual.SetCenterPoint(ui.v3((size.0 / 2.0, size.1 / 2.0)))
    }

    pub fn redraw(&self, ui: &Ui, draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        self.redraw_from(ui, (0.0, 0.0), draw)
    }

    /// Shows the part of a larger drawing that starts at `from`.
    pub fn redraw_from(&self, ui: &Ui, from: (f32, f32), draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        let surface = ui.gpu.part(from, self.size, ui.scale, |dc| {
            draw(&Canvas { dc, text: &ui.text })
        })?;
        self.brush.SetSurface(&surface)
    }

    pub fn show(&self, ui: &Ui, show: bool) -> Result<()> {
        let (opacity, blur, zoom) = if show { (1.0, 0.0, 1.0) } else { (0.0, HIDDEN_BLUR, 0.85) };
        let time = if show { 320 } else { 160 };
        ui.ease(&self.visual, "Opacity", opacity, time)?;
        ui.ease(&self.blur.Properties()?, blur::AMOUNT, blur * ui.scale, time)?;
        ui.spring_v3(&self.visual, "Scale", Vector3 { x: zoom, y: zoom, z: 1.0 })
    }

    /// Eases to any look. `blur` is in DIPs.
    pub fn look(&self, ui: &Ui, opacity: f32, blur: f32, zoom: f32, time: u64) -> Result<()> {
        ui.ease(&self.visual, "Opacity", opacity, time)?;
        ui.ease(&self.blur.Properties()?, blur::AMOUNT, blur * ui.scale, time)?;
        ui.spring_v3(&self.visual, "Scale", Vector3 { x: zoom, y: zoom, z: 1.0 })
    }

    /// Like `show`, but smaller and quicker, for signs that replace each other.
    pub fn swap(&self, ui: &Ui, show: bool) -> Result<()> {
        let (opacity, blur, zoom) = if show { (1.0, 0.0, 1.0) } else { (0.0, HIDDEN_BLUR * 0.6, 0.4) };
        ui.ease(&self.visual, "Opacity", opacity, 170)?;
        ui.ease(&self.blur.Properties()?, blur::AMOUNT, blur * ui.scale, 170)?;
        ui.spring_v3(&self.visual, "Scale", Vector3 { x: zoom, y: zoom, z: 1.0 })
    }

    /// Quick blur-through for content that changed in place.
    pub fn pulse(&self, ui: &Ui) -> Result<()> {
        let run = |on: &CompositionObject, what: &str, from: f32, to: f32| -> Result<()> {
            let a = ui.c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, from)?;
            a.InsertKeyFrame(1.0, to)?;
            a.SetDuration(ms(260))?;
            on.StartAnimation(&HSTRING::from(what), &a)
        };
        run(&self.visual.cast()?, "Opacity", 0.2, 1.0)?;
        run(&self.blur.Properties()?.cast()?, blur::AMOUNT, 6.0 * ui.scale, 0.0)
    }
}
