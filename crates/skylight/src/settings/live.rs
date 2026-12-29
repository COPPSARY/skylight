//! What moves by itself in the window: thumbs of glass that slide to what was
//! chosen, switches, and the knobs of sliders. The rest is drawn once and lies
//! between those below and those above the text.

use super::*;
use crate::views::parts::color;
use crate::views::touch::Thumb;
use std::collections::HashMap;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

/// A knob is a pill, wider than it is high.
const KNOB: (f32, f32) = (24.0, 21.0);
pub(super) const PILL: (f32, f32) = (26.0, 18.0);
pub(super) const TRACK: f32 = 6.0;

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

struct Switch {
    root: ContainerVisual,
    green: Blob,
    knob: Knob,
    on: bool,
}

impl Switch {
    fn new(ui: &Ui, put: &ContainerVisual, on: bool, stage: Option<&Stage>) -> Result<Self> {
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
    fn pulled(&self, by: f32) -> (f32, bool) {
        let (off, on) = (Self::at(false).0, Self::at(true).0);
        let x = (Self::at(self.on).0 + by).clamp(off, on);
        (x, x > (off + on) / 2.0)
    }

    /// The knob goes with the finger, and the colour comes with it.
    fn pull(&self, ui: &Ui, by: f32) -> Result<()> {
        let (off, on) = (Self::at(false).0, Self::at(true).0);
        let x = self.pulled(by).0;
        ui.ease(&self.green.visual, "Opacity", (x - off) / (on - off), 1)?;
        ui.put(&self.knob.visual, ui.v3((x, Self::at(true).1)))
    }

    fn lift(&self, ui: &Ui, on: bool) -> Result<()> {
        self.knob.lift(ui, KNOB, on)
    }

    fn turn(&mut self, ui: &Ui, on: bool) -> Result<()> {
        if self.on == on {
            return Ok(());
        }
        self.rest(ui, on)
    }

    fn rest(&mut self, ui: &Ui, on: bool) -> Result<()> {
        self.on = on;
        ui.ease(&self.green.visual, "Opacity", if on { 1.0 } else { 0.0 }, if ui.motion { 180 } else { 1 })?;
        ui.lively(&self.knob.visual, "Offset", ui.v3(Self::at(on)))
    }
}

struct Slider {
    root: ContainerVisual,
    /// Not for the colours, whose whole track says something.
    fill: Option<Blob>,
    knob: Knob,
    part: f32,
}

impl Slider {
    fn new(ui: &Ui, put: &ContainerVisual, part: f32, filled: bool, stage: Option<&Stage>) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2((SLIDER, PILL.1)))?;
        put.Children()?.InsertAtTop(&root)?;
        let fill = filled.then(|| Blob::new(ui, &root, (TRACK, TRACK), BLUE)).transpose()?;
        let knob = Knob::new(ui, &root, PILL, stage)?;
        let mut me = Self { root, fill, knob, part: -1.0 };
        me.set(ui, part, true)?;
        Ok(me)
    }

    /// Under a finger it is exactly where that is.
    fn set(&mut self, ui: &Ui, part: f32, at_once: bool) -> Result<()> {
        if self.part == part {
            return Ok(());
        }
        self.part = part;
        let x = PILL.0 / 2.0 + (SLIDER - PILL.0) * part;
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

    fn hold(&self, ui: &Ui, on: bool) -> Result<()> {
        self.knob.lift(ui, PILL, on)
    }
}

enum Part {
    Switch(Switch),
    Slider(Slider),
    Choice(Thumb),
}

/// What a part has to show: its place on the page and its value.
enum Want {
    Switch((f32, f32), bool),
    Slider((f32, f32), f32, bool),
    Choice(Option<Area>),
}

#[derive(Default)]
pub(super) struct Live {
    /// By what each one changes, so that it stays the same one when rows come
    /// and go above it.
    parts: HashMap<String, Part>,
    /// Where glass is held.
    stage: Option<Stage>,
}

impl Live {
    /// Bends what is under it while it is held.
    pub fn over(stage: Stage) -> Self {
        Self { parts: HashMap::new(), stage: Some(stage) }
    }

    /// Brings all parts in line with the page. `held` is the item under a finger.
    pub fn sync(&mut self, ui: &Ui, (below, above): (&ContainerVisual, &ContainerVisual), items: &[(usize, &Item, Range<f32>)], held: Option<usize>) -> Result<()> {
        let mut old = std::mem::take(&mut self.parts);
        for (i, item, r) in items {
            let Some((key, want)) = want(item, r) else { continue };
            // Two rows of the same name are told apart by their order.
            let key = if self.parts.contains_key(&key) { format!("{key} {i}") } else { key };
            let part = match (old.remove(&key), want) {
                (Some(Part::Switch(mut s)), Want::Switch(at, on)) => {
                    s.root.SetOffset(ui.v3(at))?;
                    s.turn(ui, on)?;
                    Part::Switch(s)
                }
                (Some(Part::Slider(mut s)), Want::Slider(at, part, _)) => {
                    s.root.SetOffset(ui.v3(at))?;
                    s.set(ui, part, held == Some(*i))?;
                    Part::Slider(s)
                }
                (Some(Part::Choice(t)), Want::Choice(area)) => {
                    t.go(ui, area)?;
                    Part::Choice(t)
                }
                (other, want) => {
                    if let Some(other) = other {
                        gone(&other, below, above)?;
                    }
                    match want {
                        Want::Switch(at, on) => {
                            let s = Switch::new(ui, above, on, self.stage.as_ref())?;
                            s.root.SetOffset(ui.v3(at))?;
                            Part::Switch(s)
                        }
                        Want::Slider(at, part, filled) => {
                            let s = Slider::new(ui, above, part, filled, self.stage.as_ref())?;
                            s.root.SetOffset(ui.v3(at))?;
                            Part::Slider(s)
                        }
                        Want::Choice(area) => {
                            let t = Thumb::new(ui, below, false)?;
                            let t = if let Some(stage) = &self.stage { t.over(stage) } else { t };
                            t.go(ui, area)?;
                            Part::Choice(t)
                        }
                    }
                }
            };
            self.parts.insert(key, part);
        }
        old.values().try_for_each(|part| gone(part, below, above))
    }

    fn part(&self, item: &Item) -> Option<&Part> {
        want(item, &(0.0..0.0)).and_then(|(key, _)| self.parts.get(&key))
    }

    /// The knob or thumb of an item is taken by a finger at `x`.
    pub fn grab(&self, ui: &Ui, item: &Item, x: f32) -> Result<()> {
        match self.part(item) {
            Some(Part::Switch(s)) => s.lift(ui, true),
            Some(Part::Slider(s)) => s.hold(ui, true),
            Some(Part::Choice(t)) => t.grab(ui, x),
            None => Ok(()),
        }
    }

    pub fn let_go(&self, ui: &Ui, item: &Item) -> Result<()> {
        match self.part(item) {
            Some(Part::Switch(s)) => s.lift(ui, false),
            Some(Part::Slider(s)) => s.hold(ui, false),
            Some(Part::Choice(t)) => t.let_go(ui),
            None => Ok(()),
        }
    }

    /// The thumb of a choice goes with the finger. Gives where its middle is.
    pub fn pull(&self, ui: &Ui, item: &Item, x: f32) -> Result<Option<f32>> {
        match (self.part(item), item) {
            (Some(Part::Choice(t)), Item::Choice { options, .. }) => {
                let all: Vec<Area> = choice_areas(options, 0.0).into_iter().map(|a| within(a, 2.0)).collect();
                t.pull(ui, x, &all)
            }
            _ => Ok(None),
        }
    }

    /// The knob of a switch goes with the finger, which moved by so much.
    pub fn pull_switch(&self, ui: &Ui, item: &Item, by: f32) -> Result<()> {
        if let Some(Part::Switch(s)) = self.part(item) { s.pull(ui, by) } else { Ok(()) }
    }

    /// It is let go there, and goes to the closer end. True if that is the other one.
    pub fn drop_switch(&mut self, ui: &Ui, item: &Item, by: f32) -> Result<bool> {
        let Some((key, _)) = want(item, &(0.0..0.0)) else { return Ok(false) };
        let Some(Part::Switch(s)) = self.parts.get_mut(&key) else { return Ok(false) };
        let (was, on) = (s.on, s.pulled(by).1);
        s.rest(ui, on)?;
        Ok(was != on)
    }
}

/// Where the switch of an item is, if it has one that can be used.
pub(super) fn switch_area(item: &Item, r: &Range<f32>) -> Option<Area> {
    match want(item, r)?.1 {
        Want::Switch(at, _) => Some((at.0, at.1, SWITCH.0, SWITCH.1)),
        _ => None,
    }
}

fn gone(part: &Part, below: &ContainerVisual, above: &ContainerVisual) -> Result<()> {
    match part {
        Part::Switch(s) => above.Children()?.Remove(&s.root),
        Part::Slider(s) => above.Children()?.Remove(&s.root),
        Part::Choice(t) => below.Children()?.Remove(&t.root),
    }
}

fn want(item: &Item, r: &Range<f32>) -> Option<(String, Want)> {
    let right = X + W - INSET;
    let middle = (r.start + r.end) / 2.0;
    match item {
        Item::Row(Row { end: End::Switch(on), label, .. }) => {
            Some((label.clone(), Want::Switch((right - SWITCH.0, middle - SWITCH.1 / 2.0), *on)))
        }
        Item::Plugin(p) if p.command.is_some() => {
            Some((format!("plugin {}", p.id), Want::Switch((right - SWITCH.0, r.start + 24.0 - SWITCH.1 / 2.0), p.on)))
        }
        Item::Slide { range, at, what, .. } => {
            let part = (at - range.0) as f32 / (range.1 - range.0).max(1) as f32;
            Some((format!("{what:?}"), Want::Slider((right - SLIDER, middle - PILL.1 / 2.0), part, !colourful(*what))))
        }
        Item::Choice { options, at, what, .. } => {
            Some((format!("{what:?}"), Want::Choice(at.map(|n| within(choice_areas(options, middle)[n], 2.0)))))
        }
        _ => None,
    }
}

/// Whether the track of a slider shows colours.
pub(super) fn colourful(what: Slide) -> bool {
    matches!(what, Slide::Hue | Slide::Rich | Slide::Light | Slide::LineHue | Slide::LineRich)
}

/// Where each option of a choice is.
pub(super) fn choice_areas(options: &[impl AsRef<str>], middle: f32) -> Vec<Area> {
    let widths = parts(options);
    let mut x = X + W - INSET - widths.iter().sum::<f32>();
    widths.into_iter().map(|w| { x += w; (x - w, middle - 15.0, w, 30.0) }).collect()
}

pub(super) fn within((x, y, w, h): Area, by: f32) -> Area {
    (x + by, y + by, w - by * 2.0, h - by * 2.0)
}
