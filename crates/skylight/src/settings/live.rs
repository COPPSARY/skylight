//! What moves by itself in the window: thumbs of glass that slide to what was
//! chosen, switches, and the knobs of sliders. The rest is drawn once and lies
//! between those below and those above the text.

use super::*;
use crate::views::parts::color;
use crate::views::touch::Thumb;
use std::collections::HashMap;
use windows::Foundation::Numerics::Vector3;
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

struct Switch {
    root: ContainerVisual,
    green: Blob,
    knob: Blob,
    on: bool,
}

impl Switch {
    fn new(ui: &Ui, put: &ContainerVisual, on: bool) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2(SWITCH))?;
        put.Children()?.InsertAtTop(&root)?;
        let green = Blob::new(ui, &root, SWITCH, GREEN)?;
        let knob = Blob::new(ui, &root, KNOB, (1.0, 1.0, 1.0))?;
        green.visual.SetOpacity(if on { 1.0 } else { 0.0 })?;
        knob.visual.SetOffset(ui.v3(Self::at(on)))?;
        Ok(Self { root, green, knob, on })
    }

    fn at(on: bool) -> (f32, f32) {
        let gap = (SWITCH.1 - KNOB.1) / 2.0;
        (if on { SWITCH.0 - KNOB.0 - gap } else { gap }, gap)
    }

    fn turn(&mut self, ui: &Ui, on: bool) -> Result<()> {
        if self.on == on {
            return Ok(());
        }
        self.on = on;
        ui.ease(&self.green.visual, "Opacity", if on { 1.0 } else { 0.0 }, if ui.motion { 180 } else { 1 })?;
        ui.lively(&self.knob.visual, "Offset", ui.v3(Self::at(on)))
    }
}

struct Slider {
    root: ContainerVisual,
    /// Not for the colours, whose whole track says something.
    fill: Option<Blob>,
    knob: Blob,
    part: f32,
}

impl Slider {
    fn new(ui: &Ui, put: &ContainerVisual, part: f32, filled: bool) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2((SLIDER, PILL.1)))?;
        put.Children()?.InsertAtTop(&root)?;
        let fill = filled.then(|| Blob::new(ui, &root, (TRACK, TRACK), BLUE)).transpose()?;
        let knob = Blob::new(ui, &root, PILL, (1.0, 1.0, 1.0))?;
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
            self.knob.visual.StopAnimation(&"Offset".into())?;
            return self.knob.visual.SetOffset(at);
        }
        ui.lively(&self.knob.visual, "Offset", at)
    }

    fn hold(&self, ui: &Ui, on: bool) -> Result<()> {
        let to = if on && ui.motion { 1.22 } else { 1.0 };
        ui.lively(&self.knob.visual, "Scale", Vector3 { x: to, y: to, z: 1.0 })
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
}

impl Live {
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
                            let s = Switch::new(ui, above, on)?;
                            s.root.SetOffset(ui.v3(at))?;
                            Part::Switch(s)
                        }
                        Want::Slider(at, part, filled) => {
                            let s = Slider::new(ui, above, part, filled)?;
                            s.root.SetOffset(ui.v3(at))?;
                            Part::Slider(s)
                        }
                        Want::Choice(area) => {
                            let t = Thumb::new(ui, below, false)?;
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

    /// The knob or thumb of an item is held, or let go.
    pub fn hold(&self, ui: &Ui, item: &Item, on: bool) -> Result<()> {
        match want(item, &(0.0..0.0)).and_then(|(key, _)| self.parts.get(&key)) {
            Some(Part::Slider(s)) => s.hold(ui, on),
            Some(Part::Choice(t)) => t.lift(ui, on),
            _ => Ok(()),
        }
    }

    /// The thumb of a choice follows the finger between its ends.
    pub fn drag(&self, ui: &Ui, item: &Item, x: f32) -> Result<()> {
        match want(item, &(0.0..0.0)).and_then(|(key, _)| self.parts.get(&key)) {
            Some(Part::Choice(t)) => t.drag(ui, x),
            _ => Ok(()),
        }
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
pub(super) fn choice_areas(options: &[&str], middle: f32) -> Vec<Area> {
    let widths = parts(options);
    let mut x = X + W - INSET - widths.iter().sum::<f32>();
    widths.into_iter().map(|w| { x += w; (x - w, middle - 15.0, w, 30.0) }).collect()
}

pub(super) fn within((x, y, w, h): Area, by: f32) -> Area {
    (x + by, y + by, w - by * 2.0, h - by * 2.0)
}
