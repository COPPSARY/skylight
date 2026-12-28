//! How buttons answer a press. The compositor runs every motion here.

use super::held::{Lens, Stage};
use super::parts::{color, icon};
use crate::render::icons::{self, Icon};
use crate::theme::{ink, inverse};
use crate::ui::{ms, Canvas, Kept, Layer, Ui};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

fn even(zoom: f32) -> Vector3 {
    Vector3 { x: zoom, y: zoom, z: 1.0 }
}

fn ease(ui: &Ui) -> Result<CubicBezierEasingFunction> {
    ui.c.CreateCubicBezierEasingFunction(Vector2 { x: 0.3, y: 0.0 }, Vector2 { x: 0.2, y: 1.0 })
}

/// Moves `what` of a visual through `steps` of (time from 0 to 1, value).
pub fn run3(ui: &Ui, on: &Visual, what: &str, steps: &[(f32, Vector3)], time: u64) -> Result<()> {
    let a = ui.c.CreateVector3KeyFrameAnimation()?;
    let ease = ease(ui)?;
    for (at, to) in steps {
        a.InsertKeyFrameWithEasingFunction(*at, *to, &ease)?;
    }
    a.SetDuration(ms(time))?;
    on.StartAnimation(&what.into(), &a)
}

pub fn run1(ui: &Ui, on: &Visual, what: &str, steps: &[(f32, f32)], time: u64) -> Result<()> {
    let a = ui.c.CreateScalarKeyFrameAnimation()?;
    for (at, to) in steps {
        a.InsertKeyFrame(*at, *to)?;
    }
    a.SetDuration(ms(time))?;
    on.StartAnimation(&what.into(), &a)
}

/// Works out `what` from numbers in `p` for every frame.
fn tie(ui: &Ui, on: &ContainerVisual, what: &str, p: &CompositionPropertySet, how: &str) -> Result<()> {
    let e = ui.c.CreateExpressionAnimationWithExpression(&how.into())?;
    e.SetReferenceParameter(&"p".into(), p)?;
    on.StartAnimation(&what.into(), &e)
}

/// Shrinks something for a moment and lets it spring back.
pub fn pop(ui: &Ui, on: &Visual, low: f32) -> Result<()> {
    if !ui.motion {
        return Ok(());
    }
    run3(ui, on, "Scale", &[(0.0, even(1.0)), (0.3, even(low)), (0.7, even(1.03)), (1.0, even(1.0))], 420)
}

/// Brings changed text in from the right, or from the left when `way` is -1.
pub fn slide(ui: &Ui, on: &Visual, home: (f32, f32), way: f32) -> Result<()> {
    if !ui.motion {
        return Ok(());
    }
    let from = ui.v3((home.0 + 26.0 * way, home.1));
    run3(ui, on, "Offset", &[(0.0, from), (1.0, ui.v3(home))], 380)
}

/// How much larger a bead is while held, on each side, and how far it follows.
const SWELL: f32 = 2.6;
const REACH: f32 = 16.0;
/// Side of the light under the finger.
const GLOW: f32 = 120.0;
/// A press shorter than this would hardly be seen.
const TAP: Duration = Duration::from_millis(120);
type Point = (f32, f32);
type Area = (f32, f32, f32, f32);
/// How much light the pointer brings, on glass and on something solid.
const LIGHT: f32 = 0.09;
const SHADE: f32 = 0.12;

/// Follows less and less the further it goes, and never past `REACH`.
fn rubber(by: f32) -> f32 {
    REACH * (1.0 - 1.0 / (by.abs() / REACH * 0.55 + 1.0)) * by.signum()
}

/// How far a bead moves and how much larger it is when pulled this far: longer
/// that way, and thinner across.
fn pulled(by: Point) -> (Point, Point) {
    let (x, y) = (rubber(by.0), rubber(by.1));
    let more = (x.abs() * 0.34 - y.abs() * 0.12, y.abs() * 0.34 - x.abs() * 0.12);
    ((x * 0.42, y * 0.42), (SWELL * 2.0 + more.0, SWELL * 2.0 + more.1))
}

/// Clear glass on whatever is pressed. It swells, glows under the finger,
/// follows it a little and springs back, like the buttons of Skylight Control.
pub struct Bead {
    root: ContainerVisual,
    body: ShapeVisual,
    outline: CompositionRoundedRectangleGeometry,
    glow: Layer,
    /// A soft light where the pointer is, before anything is pressed.
    wash: ShapeVisual,
    wash_outline: CompositionRoundedRectangleGeometry,
    lit: Cell<Option<(Area, f32)>>,
    /// Where it is at rest, as x, y, width and height, and how round at most.
    area: Cell<Area>,
    round: Cell<f32>,
    /// Since when it is held, and where the finger went down.
    held: Cell<Option<(Instant, Option<Point>)>>,
    /// How far the finger pulls it. The compositor adds that to how much it has
    /// swollen, so one is at once and the other takes its time.
    pull: RefCell<Option<CompositionPropertySet>>,
    /// What is written on it, for one that is a button itself and always there.
    label: Option<Layer>,
    /// Where its parent starts on the canvas.
    from: Cell<f32>,
    /// Follow the ink.
    _ink: [Kept; 2],
}

impl Bead {
    /// Lies below everything else in `put`, and shows only while pressed.
    pub fn new(ui: &Ui, put: &ContainerVisual) -> Result<Self> {
        let me = Self::build(ui, false)?;
        put.Children()?.InsertAtBottom(&me.root)?;
        put.Children()?.InsertAtBottom(&me.wash)?;
        me.glow.visual.SetOpacity(1.0)?;
        Ok(me)
    }

    /// A button of glass on top of `put`, or a solid one. `write` gives it a
    /// place and a label.
    pub fn button(ui: &Ui, put: &ContainerVisual, solid: bool) -> Result<Self> {
        let mut me = Self::build(ui, solid)?;
        let label = ui.layer((1.0, 1.0), |_| Ok(()))?;
        label.show(ui, true)?;
        me.root.Children()?.InsertAtTop(&me.wash)?;
        me.root.Children()?.InsertAtTop(&label.visual)?;
        me.label = Some(label);
        put.Children()?.InsertAtTop(&me.root)?;
        Ok(me)
    }

    /// Puts it at `area` of its parent, which starts at `from` on the canvas.
    pub fn write(&mut self, ui: &Ui, from: f32, area: (f32, f32, f32, f32), draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        self.label(ui, (area.2, area.3), draw)?;
        self.place(ui, from, area)
    }

    /// Writes on it, at this size.
    pub fn label(&mut self, ui: &Ui, size: (f32, f32), draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        let Some(label) = &mut self.label else { return Ok(()) };
        label.resize(ui, size)?;
        label.redraw(ui, draw)
    }

    pub fn place(&self, ui: &Ui, from: f32, area: Area) -> Result<()> {
        self.from.set(from);
        // It may be pressed right now, and swings back to its place then.
        if self.area.get() != area {
            self.lay(ui, area)?;
        }
        self.root.SetOpacity(1.0)
    }

    pub fn held(&self) -> bool {
        self.held.get().is_some()
    }

    pub fn hide(&self) -> Result<()> {
        self.root.SetOpacity(0.0)
    }

    /// A button that is not needed any more goes from where it was put.
    pub fn leave(&self, put: &ContainerVisual) -> Result<()> {
        put.Children()?.Remove(&self.root)
    }

    /// How round it is at most.
    pub fn rounded(&self, round: f32) {
        self.round.set(round);
    }

    /// Where its parent starts on the canvas.
    pub fn based(&self, from: f32) {
        self.from.set(from);
    }

    /// The pointer is on something at this area of the canvas, so round at most,
    /// or on nothing.
    pub fn hover(&self, ui: &Ui, on: Option<(Area, f32)>) -> Result<()> {
        let was = self.lit.replace(on);
        if was == on {
            return Ok(());
        }
        if let Some(((x, y, w, h), round)) = on.filter(|_| self.label.is_none()) {
            let to = ui.v3((x - self.from.get(), y));
            // Among things of one size it slides from one to the next.
            if ui.motion && was.is_some_and(|b| (b.0.2, b.0.3) == (w, h)) {
                ui.spring_v3(&self.wash, "Offset", to)?;
            } else {
                ui.put(&self.wash, to)?;
            }
            self.wash_as(ui, (w, h), round)?;
        }
        let time = if !ui.motion { 1 } else if on.is_some() { 130 } else { 200 };
        ui.ease(&self.wash, "Opacity", if on.is_some() { 1.0 } else { 0.0 }, time)
    }

    /// What the light is on.
    pub fn lit(&self) -> Option<(Area, f32)> {
        self.lit.get()
    }

    fn wash_as(&self, ui: &Ui, (w, h): (f32, f32), round: f32) -> Result<()> {
        let round = (w.min(h) / 2.0).min(round);
        self.wash.SetSize(ui.v2((w, h)))?;
        self.wash_outline.SetSize(ui.v2((w, h)))?;
        self.wash_outline.SetCornerRadius(ui.v2((round, round)))
    }

    fn build(ui: &Ui, solid: bool) -> Result<Self> {
        let c = &ui.c;
        let all = Vector2 { x: 1.0, y: 1.0 };
        let (root, body, inner) = (c.CreateContainerVisual()?, c.CreateShapeVisual()?, c.CreateContainerVisual()?);
        let outline = c.CreateRoundedRectangleGeometry()?;
        let mut inks = vec![];
        // Solid is the same glass, only so strong that nothing shines through.
        let fill = if solid { [(0.0, 1.0), (0.5, 0.93), (1.0, 0.96)] } else { [(0.0, 0.17), (0.5, 0.09), (1.0, 0.12)] };
        let mut gradient = |stops: &[(f32, f32)], to: Point| -> Result<CompositionLinearGradientBrush> {
            let brush = c.CreateLinearGradientBrush()?;
            brush.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
            brush.SetEndPoint(Vector2 { x: to.0, y: to.1 })?;
            for (at, alpha) in stops {
                let stop = c.CreateColorGradientStopWithOffsetAndColor(*at, color(ink(), *alpha))?;
                brush.ColorStops()?.Append(&stop)?;
                inks.push((stop, *alpha));
            }
            Ok(brush)
        };
        let shape = c.CreateSpriteShapeWithGeometry(&outline)?;
        shape.SetFillBrush(&gradient(&fill, (0.0, 1.0))?)?;
        shape.SetStrokeBrush(&gradient(&crate::shape::GLINT.map(|(at, part)| (at, part * 0.6)), (1.0, 1.0))?)?;
        shape.SetStrokeThickness(ui.scale)?;
        body.Shapes()?.Append(&shape)?;
        let part = |alpha: f32, dark: bool, outline: &CompositionRoundedRectangleGeometry| -> Result<(ShapeVisual, Kept)> {
            let tone = move || if dark { inverse() } else { ink() };
            let brush = c.CreateColorBrushWithColor(color(tone(), alpha))?;
            let shape = c.CreateSpriteShapeWithGeometry(outline)?;
            shape.SetFillBrush(&brush)?;
            let visual = c.CreateShapeVisual()?;
            visual.Shapes()?.Append(&shape)?;
            Ok((visual, ui.keep(move |_| brush.SetColor(color(tone(), alpha)))))
        };
        let wash_outline = c.CreateRoundedRectangleGeometry()?;
        let (wash, tint) = if solid { part(SHADE, true, &wash_outline)? } else { part(LIGHT, false, &wash_outline)? };
        wash.SetOpacity(0.0)?;
        // Many faint discs, for a light without an edge.
        let glow = ui.still((GLOW, GLOW), |c| {
            let faint = c.white(0.032)?;
            (1..=16).for_each(|i| c.disc((GLOW / 2.0, GLOW / 2.0), GLOW / 2.0 * (i as f32 / 16.0).powf(0.8), &faint));
            Ok(())
        })?;
        glow.look(ui, 0.0, 0.0, 1.0, 1)?;
        glow.visual.StopAnimation(&"Opacity".into())?;
        inner.SetRelativeSizeAdjustment(all)?;
        inner.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;
        inner.Children()?.InsertAtTop(&glow.visual)?;
        root.Children()?.InsertAtTop(&body)?;
        root.Children()?.InsertAtTop(&inner)?;
        root.SetOpacity(0.0)?;
        Ok(Self {
            root, body, outline, glow, wash, wash_outline, lit: Cell::default(), area: Cell::default(), round: Cell::new(f32::MAX),
            held: Cell::default(), pull: RefCell::default(), label: None, from: Cell::default(),
            _ink: [ui.keep(move |_| inks.iter().try_for_each(|(stop, alpha)| stop.SetColor(color(ink(), *alpha)))), tint],
        })
    }

    /// A round one. `at` is the centre, in the space of the parent.
    pub fn press(&self, ui: &Ui, at: Point, radius: f32) -> Result<()> {
        self.press_on(ui, (at.0 - radius, at.1 - radius, radius * 2.0, radius * 2.0))
    }

    /// Something at this area of the canvas, so round at most.
    pub fn press_at(&self, ui: &Ui, (x, y, w, h): Area, round: f32) -> Result<()> {
        self.round.set(round);
        self.push(ui, (x - self.from.get(), y, w, h))
    }

    pub fn press_on(&self, ui: &Ui, area: (f32, f32, f32, f32)) -> Result<()> {
        self.round.set(f32::MAX);
        self.push(ui, area)
    }

    fn push(&self, ui: &Ui, area: Area) -> Result<()> {
        if !ui.motion {
            return Ok(());
        }
        let (x, y, w, h) = area;
        self.held.set(Some((Instant::now(), None)));
        self.lay(ui, area)?;
        self.shine(ui, (self.from.get() + x + w / 2.0, y + h / 2.0))?;
        ui.ease(&self.fades()?, "Opacity", 1.0, 100)?;
        // A new one each time, as a spring does not let go of the old.
        let p = ui.c.CreatePropertySet()?;
        self.pull.replace(Some(p.clone()));
        self.pull(ui, (0.0, 0.0))?;
        p.InsertScalar(&"swell".into(), 0.0)?;
        ui.spring_on(&p, "swell", 1.0, 0.0)?;
        let at = ui.v3((x, y));
        tie(ui, &self.root, "Offset", &p, &format!("Vector3({} + p.x, {} + p.y, 0)", at.x, at.y))?;
        tie(ui, &self.root, "Scale", &p, "Vector3(1 + p.wide * p.swell, 1 + p.high * p.swell, 1)")
    }

    /// A button stays, so only its light goes.
    fn fades(&self) -> Result<Visual> {
        if self.label.is_some() { self.glow.visual.cast() } else { self.root.cast() }
    }

    fn lay(&self, ui: &Ui, area: (f32, f32, f32, f32)) -> Result<()> {
        let (x, y, w, h) = area;
        let size = ui.v2((w, h));
        let round = (w.min(h) / 2.0).min(self.round.get());
        self.area.set(area);
        if self.label.is_some() {
            self.wash_as(ui, (w, h), round)?;
        }
        for what in ["Offset", "Scale"] {
            self.root.StopAnimation(&what.into())?;
        }
        self.root.SetSize(size)?;
        self.root.SetCenterPoint(ui.v3((w / 2.0, h / 2.0)))?;
        self.root.SetOffset(ui.v3((x, y)))?;
        self.root.SetScale(even(1.0))?;
        self.body.SetSize(size)?;
        self.outline.SetSize(size)?;
        self.outline.SetCornerRadius(ui.v2((round, round)))
    }

    /// The light, at a point on the canvas.
    fn shine(&self, ui: &Ui, at: Point) -> Result<()> {
        let (x, y, ..) = self.area.get();
        self.glow.visual.SetOffset(ui.v3((at.0 - self.from.get() - x - GLOW / 2.0, at.1 - y - GLOW / 2.0)))
    }

    fn pull(&self, ui: &Ui, by: Point) -> Result<()> {
        let pull = self.pull.borrow();
        let Some(p) = pull.as_ref() else { return Ok(()) };
        let (_, _, w, h) = self.area.get();
        let (shift, more) = pulled(by);
        for (name, to) in [("x", shift.0 * ui.scale), ("y", shift.1 * ui.scale), ("wide", more.0 / w), ("high", more.1 / h)] {
            p.InsertScalar(&name.into(), to)?;
        }
        Ok(())
    }

    /// The finger is here now, on the canvas.
    pub fn follow(&self, ui: &Ui, at: Point) -> Result<()> {
        let Some((since, from)) = self.held.get() else { return Ok(()) };
        self.shine(ui, at)?;
        match from {
            None => self.held.set(Some((since, Some(at)))),
            Some(from) => self.pull(ui, (at.0 - from.0, at.1 - from.1))?,
        }
        Ok(())
    }

    pub fn let_go(&self, ui: &Ui) -> Result<()> {
        let Some((since, _)) = self.held.take() else { return Ok(()) };
        self.pull.take();
        let (x, y, w, h) = self.area.get();
        let v: Visual = self.root.cast()?;
        ui.lively(&self.root, "Offset", ui.v3((x, y)))?;
        if since.elapsed() > TAP {
            ui.lively(&self.root, "Scale", even(1.0))?;
            return run1(ui, &self.fades()?, "Opacity", &[(1.0, 0.0)], 480);
        }
        // All of it, only quicker.
        let large = Vector3 { x: 1.0 + SWELL * 2.0 / w, y: 1.0 + SWELL * 2.0 / h, z: 1.0 };
        run3(ui, &v, "Scale", &[(0.22, large), (0.55, even(0.985)), (1.0, even(1.0))], 520)?;
        run1(ui, &self.fades()?, "Opacity", &[(0.18, 1.0), (0.4, 0.85), (1.0, 0.0)], 560)
    }
}

/// How much a thumb grows on each side while it is held.
const LIFT: f32 = 3.2;

/// Glass that lies on one of several things and slides to another.
pub struct Thumb {
    pub root: ContainerVisual,
    body: ShapeVisual,
    outline: CompositionRoundedRectangleGeometry,
    /// Where it is or on its way to, once it is anywhere.
    area: Cell<Option<(f32, f32, f32, f32)>>,
    /// Slides up and down, not sideways.
    upright: bool,
    /// How far from its middle a finger holds it.
    held: Cell<Option<f32>>,
    /// Where the finger has it, and how far it still is from there.
    pull: RefCell<Option<CompositionPropertySet>>,
    /// Where it was before the place it is on its way to, and since when.
    before: Cell<Option<(Area, Instant)>>,
    /// Where it bends what is under it while it is held, and the glass that does.
    stage: Option<Stage>,
    lens: RefCell<Option<Lens>>,
}

impl Thumb {
    /// Lies on top of all else that is in `put` so far.
    pub fn new(ui: &Ui, put: &ContainerVisual, upright: bool) -> Result<Self> {
        let c = &ui.c;
        let (root, body) = (c.CreateContainerVisual()?, c.CreateShapeVisual()?);
        let outline = c.CreateRoundedRectangleGeometry()?;
        let gradient = |stops: &[(f32, f32)], to: Point| -> Result<CompositionLinearGradientBrush> {
            let brush = c.CreateLinearGradientBrush()?;
            brush.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
            brush.SetEndPoint(Vector2 { x: to.0, y: to.1 })?;
            for (at, alpha) in stops {
                brush.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*at, color((1.0, 1.0, 1.0), *alpha))?)?;
            }
            Ok(brush)
        };
        let shape = c.CreateSpriteShapeWithGeometry(&outline)?;
        shape.SetFillBrush(&gradient(&[(0.0, 0.25), (0.5, 0.15), (1.0, 0.19)], (0.0, 1.0))?)?;
        shape.SetStrokeBrush(&gradient(&crate::shape::GLINT.map(|(at, part)| (at, part * 0.6)), (1.0, 1.0))?)?;
        shape.SetStrokeThickness(ui.scale)?;
        body.Shapes()?.Append(&shape)?;
        root.Children()?.InsertAtTop(&body)?;
        root.SetOpacity(0.0)?;
        put.Children()?.InsertAtTop(&root)?;
        Ok(Self { root, body, outline, area: Cell::default(), upright, held: Cell::default(), pull: RefCell::default(), before: Cell::default(), stage: None, lens: RefCell::default() })
    }

    /// While it is held it lies over all else there, and bends it.
    pub fn over(mut self, stage: &Stage) -> Self {
        self.stage = Some(stage.clone());
        self
    }

    /// Slides to an area, or goes away without one. It is just there the first time,
    /// and when all that it lies on moved.
    pub fn go(&self, ui: &Ui, area: Option<(f32, f32, f32, f32)>) -> Result<()> {
        let before = self.area.replace(area);
        // It is where the finger is, and goes there once that lets go.
        if self.held.get().is_some() && area.is_some() {
            return Ok(());
        }
        let Some((x, y, w, h)) = area.filter(|_| before != area) else {
            return if area.is_none() && before.is_some() { self.root.SetOpacity(0.0) } else { Ok(()) };
        };
        let round = (w.min(h) / 2.0).min(13.0);
        // The shape must have room for the larger of both sizes.
        self.root.SetCenterPoint(ui.v3((w / 2.0, h / 2.0)))?;
        self.outline.SetCornerRadius(ui.v2((round, round)))?;
        self.root.SetOpacity(1.0)?;
        let slides = ui.motion && before.is_some_and(|b| self.upright || (b.1 - y).abs() < 0.5);
        self.before.set(before.filter(|_| slides).map(|b| (b, Instant::now())));
        self.body.SetSize(ui.v2(if slides { (w.max(before.unwrap_or_default().2) + 30.0, h + 4.0) } else { (w, h) }))?;
        if slides {
            ui.spring_v3(&self.root, "Offset", ui.v3((x, y)))?;
            return ui.spring_v2(&self.outline, "Size", ui.v2((w, h)));
        }
        self.root.StopAnimation(&"Offset".into())?;
        self.outline.StopAnimation(&"Size".into())?;
        self.root.SetOffset(ui.v3((x, y)))?;
        self.outline.SetSize(ui.v2((w, h)))
    }

    /// A finger takes it at this place, across or down.
    pub fn grab(&self, ui: &Ui, at: f32) -> Result<()> {
        let Some(area) = self.area.get() else { return Ok(()) };
        let (from, long) = self.along(area);
        self.held.set(Some(at - from - long / 2.0));
        if ui.motion {
            let p = ui.c.CreatePropertySet()?;
            p.InsertScalar(&"at".into(), from * ui.scale)?;
            p.InsertScalar(&"behind".into(), 0.0)?;
            // It may have set out only now, from where another choice was.
            if let Some((old, _)) = self.before.take().filter(|b| b.1.elapsed() < TAP) {
                let a = ui.c.CreateScalarKeyFrameAnimation()?;
                a.InsertKeyFrame(0.0, (self.along(old).0 - from) * ui.scale)?;
                a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease(ui)?)?;
                a.SetDuration(ms(220))?;
                p.StartAnimation(&"behind".into(), &a)?;
            }
            let side = ui.v3((area.0, area.1));
            let way = if self.upright { format!("Vector3({}, p.at + p.behind, 0)", side.x) } else { format!("Vector3(p.at + p.behind, {}, 0)", side.y) };
            tie(ui, &self.root, "Offset", &p, &way)?;
            self.pull.replace(Some(p));
        }
        self.lift(ui, true)
    }

    /// Goes with the finger, from the first of these to the last and a little past
    /// them. As wide as what it is on. Gives where its middle is then.
    pub fn pull(&self, ui: &Ui, at: f32, all: &[(f32, f32, f32, f32)]) -> Result<Option<f32>> {
        let (Some(held), Some((_, _, w, h))) = (self.held.get(), self.area.get()) else { return Ok(None) };
        let all: Vec<_> = all.iter().map(|a| self.along(*a)).collect();
        let Some((from, long)) = pulled_to(at - held, &all) else { return Ok(None) };
        if ui.motion {
            let size = if self.upright { (w, long) } else { (long, h) };
            let widest = all.iter().map(|a| a.1).fold(long, f32::max) + 30.0;
            self.body.SetSize(ui.v2(if self.upright { (w, widest) } else { (widest, h) }))?;
            self.root.SetCenterPoint(ui.v3((size.0 / 2.0, size.1 / 2.0)))?;
            ui.put_size(&self.outline, ui.v2(size))?;
            if let Some(p) = self.pull.borrow().as_ref() {
                p.InsertScalar(&"at".into(), from * ui.scale)?;
            }
        }
        Ok(Some((at - held).clamp(from, from + long)))
    }

    /// The finger lets go. It slides to where it belongs now.
    pub fn let_go(&self, ui: &Ui) -> Result<()> {
        if self.held.take().is_none() {
            return Ok(());
        }
        self.pull.take();
        if let Some((x, y, w, h)) = self.area.get().filter(|_| ui.motion) {
            self.root.SetCenterPoint(ui.v3((w / 2.0, h / 2.0)))?;
            ui.lively(&self.root, "Offset", ui.v3((x, y)))?;
            ui.spring_v2(&self.outline, "Size", ui.v2((w, h)))?;
        } else if let Some(area) = self.area.take() {
            self.go(ui, Some(area))?;
        }
        self.lift(ui, false)
    }

    /// Where it starts and how long it is, the way it slides.
    fn along(&self, (x, y, w, h): (f32, f32, f32, f32)) -> (f32, f32) {
        if self.upright { (y, h) } else { (x, w) }
    }

    /// Larger while it is held.
    fn lift(&self, ui: &Ui, on: bool) -> Result<()> {
        let Some((_, _, w, h)) = self.area.get() else { return Ok(()) };
        let more = if on && ui.motion { LIFT * 2.0 } else { 0.0 };
        ui.lively(&self.root, "Scale", Vector3 { x: 1.0 + more / w, y: 1.0 + more / h, z: 1.0 })?;
        // The next one may be longer.
        let most = if self.upright { (w + 20.0, h * 1.5 + 40.0) } else { (w * 1.5 + 40.0, h + 20.0) };
        // Without that glass it stays the clear one that it is.
        let new = self.stage.as_ref().filter(|_| on && ui.motion).and_then(|s| s.lens(ui, &self.root, &self.outline, most, 13.0).ok().flatten());
        let held = new.is_some();
        let old = self.lens.replace(new);
        if held || old.is_some() {
            ui.ease(&self.body, "Opacity", if held { 0.0 } else { 1.0 }, if held { 110 } else { 260 })?;
        }
        old.map_or(Ok(()), |lens| lens.leave(ui))
    }
}

/// Where something starts and how long it is with its middle pulled to `to`, over
/// places that each have a start and a length. Past the ends it gives only a little.
fn pulled_to(to: f32, all: &[(f32, f32)]) -> Option<(f32, f32)> {
    let middle = |a: &(f32, f32)| a.0 + a.1 / 2.0;
    let kept = to.clamp(middle(all.first()?), middle(all.last()?));
    // Between two it is between their lengths.
    let at = all.iter().rposition(|a| middle(a) <= kept)?;
    let long = all.get(at + 1).map_or(all[at].1, |next| {
        let part = (kept - middle(&all[at])) / (middle(next) - middle(&all[at])).max(0.01);
        all[at].1 + (next.1 - all[at].1) * part
    });
    Some((kept + rubber(to - kept) * 0.5 - long / 2.0, long))
}

/// Skip button: its arrows move along, one leaves and a new one comes in.
pub struct Skip {
    pub root: ContainerVisual,
    arrows: Vec<Layer>,
    way: f32,
}

/// Size of a skip button, of one arrow, and from one arrow to the next.
const SKIP: f32 = 32.0;
const ARROW: f32 = 22.0;
const APART: f32 = 12.5;

impl Skip {
    /// `way` is 1 for forward and -1 for back.
    pub fn new(ui: &Ui, way: f32) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2((SKIP, SKIP)))?;
        root.SetCenterPoint(ui.v3((SKIP / 2.0, SKIP / 2.0)))?;
        let mut arrows = vec![];
        for _ in 0..3 {
            let arrow = ui.still((ARROW, ARROW), |c| icon(c, &icons::PLAY, (ARROW / 2.0 - 1.15, ARROW / 2.0), ARROW, 1.0))?;
            // The layer's own fade is not needed: its parent is shown or not.
            arrow.show(ui, true)?;
            let holder = ui.c.CreateContainerVisual()?;
            holder.SetSize(ui.v2((ARROW, ARROW)))?;
            holder.SetCenterPoint(ui.v3((ARROW / 2.0, ARROW / 2.0)))?;
            if way < 0.0 {
                holder.SetRotationAngleInDegrees(180.0)?;
            }
            holder.Children()?.InsertAtTop(&arrow.visual)?;
            root.Children()?.InsertAtTop(&holder)?;
            arrows.push(arrow);
        }
        let me = Self { root, arrows, way };
        for i in 0..3 {
            let holder = me.holder(i)?;
            holder.SetOffset(me.slot(ui, i))?;
            holder.SetScale(even(if i == 0 { 0.0 } else { 1.0 }))?;
        }
        Ok(me)
    }

    fn holder(&self, i: usize) -> Result<Visual> {
        self.arrows[i].visual.Parent()?.cast()
    }

    /// Places in the direction of travel. 0 and 3 are where arrows are gone.
    fn slot(&self, ui: &Ui, i: usize) -> Vector3 {
        let along = (i as f32 - 1.5) * APART * self.way;
        ui.v3((SKIP / 2.0 + along - ARROW / 2.0, SKIP / 2.0 - ARROW / 2.0))
    }

    pub fn play(&self, ui: &Ui) -> Result<()> {
        if !ui.motion {
            return Ok(());
        }
        for i in 0..3 {
            let holder = self.holder(i)?;
            // Ends looking as it began, so nothing has to be put back but the
            // last arrow, which starts over from the first place next time.
            let zoom = |slot: usize| even(if slot == 0 || slot == 3 { 0.0 } else { 1.0 });
            run3(ui, &holder, "Offset", &[(0.0, self.slot(ui, i)), (1.0, self.slot(ui, i + 1))], 360)?;
            run3(ui, &holder, "Scale", &[(0.0, zoom(i)), (1.0, zoom(i + 1))], 360)?;
        }
        Ok(())
    }
}

/// Play and pause in one place, turning into each other.
pub struct Toggle {
    pub root: ContainerVisual,
    play: Layer,
    pause: Layer,
    pub playing: bool,
}

const TOGGLE: f32 = 48.0;

impl Toggle {
    pub fn new(ui: &Ui, playing: bool) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2((TOGGLE, TOGGLE)))?;
        root.SetCenterPoint(ui.v3((TOGGLE / 2.0, TOGGLE / 2.0)))?;
        let glyph = |what: &'static Icon| {
            ui.still((TOGGLE, TOGGLE), move |c| icon(c, what, (TOGGLE / 2.0, TOGGLE / 2.0), 40.0, 1.0))
        };
        let me = Self { play: glyph(&icons::PLAY)?, pause: glyph(&icons::PAUSE)?, root, playing };
        me.root.Children()?.InsertAtTop(&me.play.visual)?;
        me.root.Children()?.InsertAtTop(&me.pause.visual)?;
        me.play.show(ui, !playing)?;
        me.pause.show(ui, playing)?;
        Ok(me)
    }

    pub fn set(&mut self, ui: &Ui, playing: bool) -> Result<()> {
        if self.playing == playing {
            return Ok(());
        }
        self.playing = playing;
        self.play.swap(ui, !playing)?;
        self.pause.swap(ui, playing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thumb_goes_with_the_finger_and_stops_at_the_ends() {
        let all = [(0.0, 40.0), (40.0, 60.0), (100.0, 20.0)];
        assert_eq!(pulled_to(20.0, &all), Some((0.0, 40.0)));
        assert_eq!(pulled_to(70.0, &all), Some((40.0, 60.0)));
        // Halfway it is half as much longer, and its middle is where the finger is.
        assert_eq!(pulled_to(45.0, &all), Some((20.0, 50.0)));
        for (to, end) in [(-300.0, 20.0), (900.0, 110.0)] {
            let (from, long) = pulled_to(to, &all).unwrap();
            let past = from + long / 2.0 - end;
            assert!(past.signum() == (to - end).signum() && past.abs() > 2.0 && past.abs() <= REACH / 2.0, "{past}");
        }
        assert_eq!(pulled_to(5.0, &[]), None);
    }

    #[test]
    fn a_bead_follows_only_a_little() {
        let rest = pulled((0.0, 0.0));
        assert_eq!(rest, ((0.0, 0.0), (SWELL * 2.0, SWELL * 2.0)));
        let mut last = 0.0;
        for by in [2.0, 8.0, 30.0, 200.0, 5000.0] {
            let (at, more) = pulled((by, 0.0));
            assert!(at.0 > last && at.0 < REACH * 0.42 && at.1 == 0.0, "{by}: {at:?}");
            assert!(more.0 > rest.1.0 && more.1 < rest.1.1, "longer and thinner: {more:?}");
            assert_eq!(pulled((-by, 0.0)).0.0, -at.0);
            last = at.0;
        }
    }
}
