//! How buttons answer a press. The compositor runs every motion here.

use super::parts::{color, icon};
use crate::render::icons::{self, Icon};
use crate::theme::{ink, inverse};
use crate::ui::{ms, Canvas, Kept, Layer, Ui};
use std::cell::Cell;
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
            held: Cell::default(), label: None, from: Cell::default(),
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
        self.pull(ui, (0.0, 0.0))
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
        let (x, y, w, h) = self.area.get();
        let (shift, more) = pulled(by);
        ui.lively(&self.root, "Offset", ui.v3((x + shift.0, y + shift.1)))?;
        ui.lively(&self.root, "Scale", Vector3 { x: 1.0 + more.0 / w, y: 1.0 + more.1 / h, z: 1.0 })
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
        Ok(Self { root, body, outline, area: Cell::default(), upright })
    }

    /// Slides to an area, or goes away without one. It is just there the first time,
    /// and when all that it lies on moved.
    pub fn go(&self, ui: &Ui, area: Option<(f32, f32, f32, f32)>) -> Result<()> {
        let before = self.area.replace(area);
        let Some((x, y, w, h)) = area.filter(|_| before != area) else {
            return if area.is_none() && before.is_some() { self.root.SetOpacity(0.0) } else { Ok(()) };
        };
        let round = (w.min(h) / 2.0).min(13.0);
        // The shape must have room for the larger of both sizes.
        self.root.SetCenterPoint(ui.v3((w / 2.0, h / 2.0)))?;
        self.outline.SetCornerRadius(ui.v2((round, round)))?;
        self.root.SetOpacity(1.0)?;
        let slides = ui.motion && before.is_some_and(|b| self.upright || (b.1 - y).abs() < 0.5);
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

    /// Larger while it is held.
    pub fn lift(&self, ui: &Ui, on: bool) -> Result<()> {
        let Some((x, y, w, h)) = self.area.get() else { return Ok(()) };
        let more = if on && ui.motion { LIFT * 2.0 } else { 0.0 };
        if !on {
            ui.lively(&self.root, "Offset", ui.v3((x, y)))?;
        }
        ui.lively(&self.root, "Scale", Vector3 { x: 1.0 + more / w, y: 1.0 + more / h, z: 1.0 })
    }

    /// Follows a finger that pulls it, by how far that is from its middle.
    pub fn drag(&self, ui: &Ui, x: f32) -> Result<()> {
        let Some((left, y, w, _)) = self.area.get() else { return Ok(()) };
        ui.spring_v3(&self.root, "Offset", ui.v3((left + rubber(x - left - w / 2.0), y)))
    }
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
