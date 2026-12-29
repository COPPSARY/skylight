//! What moves by itself in the window: thumbs of glass that slide to what was
//! chosen, switches, and the knobs of sliders. The rest is drawn once and lies
//! between those below and those above the text.

use super::*;
pub(super) use crate::views::controls::{PILL, TRACK};
use crate::views::controls::{Slider, Switch};
use crate::views::touch::Thumb;
use std::collections::HashMap;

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
                            let s = Slider::new(ui, above, SLIDER, part, filled, self.stage.as_ref())?;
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
