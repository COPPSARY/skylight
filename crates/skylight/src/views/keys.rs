//! The buttons of a card, each of glass and with its label on it, so that all of
//! it swells and follows the finger.

use super::parts::tinted;
use super::shelf::Area;
use super::touch::Bead;
use crate::render::icons::Icon;
use crate::render::text::{style, Align, Style};
use crate::ui::Ui;
use windows::core::Result;
use windows::UI::Composition::ContainerVisual;

type Rgb = (f32, f32, f32);

/// A button as it should be now.
#[derive(Clone)]
pub struct Key {
    /// It stays the same one for as long as this does.
    pub id: u64,
    pub area: Area,
    pub icon: Option<&'static Icon>,
    pub said: String,
    /// The one that is meant most is solid.
    pub first: bool,
    /// None for the usual ink.
    pub tint: Option<Rgb>,
    pub alpha: f32,
}

impl Key {
    pub fn word(id: u64, area: Area, said: &str) -> Self {
        Self { id, area, icon: None, said: said.into(), first: false, tint: None, alpha: 1.0 }
    }

    /// The same to look at, wherever it is.
    fn same(&self, other: &Self) -> bool {
        let icon = |k: &Self| k.icon.map(std::ptr::from_ref);
        (self.area.2, self.area.3, &self.said, self.tint, self.alpha) == (other.area.2, other.area.3, &other.said, other.tint, other.alpha)
            && icon(self) == icon(other)
    }
}

struct Made {
    first: bool,
    bead: Bead,
    id: u64,
    /// What is on it.
    written: Option<Key>,
}

/// Side of an icon beside words, and the room between the two.
const SIGN: f32 = 16.0;
const GAP: f32 = 5.0;
/// From this height on the icon is large and above the words, and how round that is.
const HIGH: f32 = 50.0;
pub const ROUND: f32 = 16.0;

fn look(high: f32) -> Style {
    if high >= HIGH {
        style(11.5, 580.0, Align::Center)
    } else if high < 30.0 {
        style(12.5, 600.0, Align::Left)
    } else {
        style(14.5, 620.0, Align::Left)
    }
}

/// How wide one of this height is with an icon and these words.
pub fn wide(ui: &Ui, said: &str, high: f32) -> Result<f32> {
    Ok(ui.text.width(said, look(high))?.ceil() + SIGN + GAP + high * 0.8)
}

#[derive(Default)]
pub struct Keys {
    all: Vec<Made>,
}

impl Keys {
    /// Brings them in line with `want`, on a card that starts at `from` on the canvas.
    pub fn lay(&mut self, ui: &Ui, put: &ContainerVisual, from: f32, want: &[Key]) -> Result<()> {
        let mut before = std::mem::take(&mut self.all);
        for key in want {
            let old = before.iter().position(|m| m.id == key.id && m.first == key.first);
            let mut made = match old {
                Some(at) => before.swap_remove(at),
                None => Made { id: key.id, first: key.first, bead: Bead::button(ui, put, key.first)?, written: None },
            };
            if !made.written.as_ref().is_some_and(|w| w.same(key)) {
                let (w, h) = (key.area.2, key.area.3);
                made.bead.label(ui, (w, h), |c| {
                    let ink = key.tint.unwrap_or(if key.first { crate::theme::inverse() } else { crate::theme::ink() });
                    if h >= HIGH {
                        if let Some(icon) = key.icon {
                            tinted(c, icon, (w / 2.0, h * 0.37), 22.0, ink, key.alpha)?;
                        }
                        let look = c.text.fit(&key.said, look(h), w - 10.0)?;
                        return c.text.draw(c.dc, &key.said, look, (5.0, h - 22.0, w - 10.0, 15.0), &c.color(ink, key.alpha)?);
                    }
                    let sign = if key.said.is_empty() { h * 0.54 } else { SIGN };
                    let lead = if key.icon.is_some() && !key.said.is_empty() { SIGN + GAP } else { 0.0 };
                    // Both together are in the middle.
                    let look = c.text.fit(&key.said, look(h), w - lead - 12.0)?;
                    let words = c.text.width(&key.said, look)?.min(w - lead - 12.0);
                    let x = (w - lead - words) / 2.0;
                    if let Some(icon) = key.icon {
                        let at = if key.said.is_empty() { w / 2.0 } else { x + sign / 2.0 };
                        tinted(c, icon, (at, h / 2.0), sign, ink, key.alpha)?;
                    }
                    c.text.draw(c.dc, &key.said, look, (x + lead, 0.0, words + 2.0, h), &c.color(ink, key.alpha)?)
                })?;
                made.written = Some(key.clone());
            }
            if key.area.3 >= HIGH {
                made.bead.rounded(ROUND);
            }
            made.bead.place(ui, from, key.area)?;
            self.all.push(made);
        }
        before.iter().try_for_each(|m| m.bead.leave(put))
    }

    pub fn get(&self, id: u64) -> Option<&Bead> {
        self.all.iter().find(|m| m.id == id).map(|m| &m.bead)
    }

    /// All are written again, as the ink changed.
    pub fn repaint(&mut self) {
        self.all.iter_mut().for_each(|m| m.written = None);
    }
}
