//! A closer look at one thing from the shelf, in place of all of them.

use super::keys::{self, Key};
use super::parts::icon;
use super::shelf::{draw_link, holds, Area, BLUE, FOOT, HEAD, PAD, RED};
use super::{key, Target};
use crate::i18n::tr;
use crate::render::icons;
use crate::render::text::{style, Align, Style};
use crate::sources::peek::Look;
use crate::sources::shelf::{Item, Thing};
use crate::ui::{Canvas, Ui};
use windows::core::Result;

/// Height of what is looked at, and the room around it.
const BODY: f32 = 196.0;
const ROOM: f32 = 10.0;
const GAP: f32 = 10.0;
/// Height of the buttons below it, and the room between two.
const HIGH: f32 = 58.0;
const APART: f32 = 8.0;
/// Height of the whole card.
pub const TALL: f32 = HEAD + BODY + GAP + HIGH + FOOT;
/// An icon is not shown larger than this.
const ICON: f32 = 96.0;
const WORDS: Style = style(12.5, 450.0, Align::Left);
/// Room above and below the words, and beside them, where the arrows are.
const MARGIN: f32 = 14.0;
const BESIDE: f32 = 44.0;

/// What can be pressed.
#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub enum Spot {
    Back,
    Before,
    Next,
    /// The thing itself, to drag it out.
    Body,
    Drag,
    Open,
    Copy,
    Pin,
    Remove,
}

pub struct Peek {
    pub id: u64,
    pub look: Look,
    pub about: String,
    /// How far a long text is scrolled, and how high it is.
    from: f32,
    long: f32,
    pub copied: bool,
}

fn body(width: f32) -> Area {
    (PAD, HEAD, width - PAD * 2.0, BODY)
}

/// Pixels that a picture can use, on a card this wide.
pub fn room(width: f32, scale: f32) -> (u32, u32) {
    let px = |v: f32| ((v - ROOM * 2.0) * scale) as u32;
    (px(width - PAD * 2.0), px(BODY))
}

/// Everything that can be pressed, what lies on top first. `many` is whether
/// there are others, and `opens` whether there is an app for it.
fn spots(width: f32, many: bool, opens: bool) -> Vec<(Spot, Area)> {
    let (x, y, w, h) = body(width);
    let mut all = vec![(Spot::Back, (PAD - 8.0, 8.0, 34.0, 32.0))];
    if many {
        let top = y + h / 2.0 - 18.0;
        all.extend([(Spot::Before, (x + 2.0, top, 36.0, 36.0)), (Spot::Next, (x + w - 38.0, top, 36.0, 36.0))]);
    }
    let low = y + h + GAP;
    // What takes it off is at the end, away from what is used most.
    let row = [Spot::Drag, Spot::Open, Spot::Copy, Spot::Pin, Spot::Remove].into_iter().filter(|s| opens || *s != Spot::Open);
    let n = if opens { 5.0 } else { 4.0 };
    let wide = (w - APART * (n - 1.0)) / n;
    all.extend(row.enumerate().map(|(i, spot)| (spot, (x + (wide + APART) * i as f32, low, wide, HIGH))));
    all.push((Spot::Body, (x, y, w, h)));
    all
}

fn opens(what: &Thing) -> bool {
    !matches!(what, Thing::Text(_))
}

impl Peek {
    pub fn new(id: u64) -> Self {
        Self { id, look: Look::Loading, about: String::new(), from: 0.0, long: 0.0, copied: false }
    }

    /// It was read. Measures it, to know how far it scrolls.
    pub fn show(&mut self, ui: &Ui, width: f32, look: Look, about: String) -> Result<()> {
        (self.look, self.about, self.from) = (look, about, 0.0);
        self.measure(ui, width)
    }

    pub fn measure(&mut self, ui: &Ui, width: f32) -> Result<()> {
        self.long = match &self.look {
            Look::Text(text) if !text.is_empty() => ui.text.height(text, WORDS, body(width).2 - BESIDE * 2.0)?,
            _ => 0.0,
        };
        Ok(())
    }

    /// True if that moved it.
    pub fn scroll(&mut self, by: f32) -> bool {
        let end = (self.long - (BODY - MARGIN * 2.0)).max(0.0);
        let to = (self.from + by).clamp(0.0, end);
        std::mem::replace(&mut self.from, to) != to
    }

    pub fn at(&self, width: f32, many: bool, what: &Thing, x: f32, y: f32) -> Option<(Spot, Area)> {
        spots(width, many, opens(what)).into_iter().find(|(_, area)| holds(*area, x, y))
    }

    pub fn draw(&self, ui: &Ui, c: &Canvas, item: &Item, width: f32) -> Result<()> {
        let (x, y, w, h) = body(width);
        icon(c, &icons::BACK, (PAD + 7.0, 24.0), 19.0, 0.85)?;
        let small = style(12.5, 520.0, Align::Right);
        let about = ui.text.width(&self.about, small)?.min(150.0) + 2.0;
        c.text.draw(c.dc, &self.about, small, (x + w - about, 14.5, about, 20.0), &c.white(0.5)?)?;
        let name = (PAD + 24.0, 14.0, w - about - 34.0, 20.0);
        c.text.draw(c.dc, &item.what.name(), style(14.0, 650.0, Align::Left), name, &c.white(0.95)?)?;

        c.card((x, y, w, h), 14.0, &c.white(0.06)?);
        c.within((x, y, w, h), |c| self.draw_body(ui, c, item, (x, y, w, h)))?;

        Ok(())
    }

    /// Its buttons as they are now.
    pub fn keys(&self, item: &Item, width: f32, many: bool) -> Vec<Key> {
        let make = |(spot, area): (Spot, Area)| {
            let (icon, said) = match spot {
                Spot::Back | Spot::Body => return None,
                Spot::Before => (Some(&icons::BACK), ""),
                Spot::Next => (Some(&icons::MORE), ""),
                Spot::Drag => (Some(&icons::POINTER), tr("Drag")),
                Spot::Open => (Some(&icons::GO), tr("Open")),
                Spot::Copy if self.copied => (Some(&icons::CHECK), tr("Copied")),
                Spot::Copy => (Some(&icons::COPY), tr("Copy")),
                Spot::Pin if item.pinned => (Some(&icons::PIN), tr("Pinned")),
                Spot::Pin => (Some(&icons::PIN_LINE), tr("Pin")),
                Spot::Remove => (Some(&icons::TRASH), tr("Remove")),
            };
            // Smaller than the room to press them.
            let less = if said.is_empty() { 4.0 } else { 0.0 };
            let area = (area.0 + less, area.1 + less, area.2 - less * 2.0, area.3 - less * 2.0);
            let alpha = if spot == Spot::Drag && item.missing { 0.35 } else { 1.0 };
            let tint = match spot {
                Spot::Remove => Some(RED),
                Spot::Pin if item.pinned => Some(BLUE),
                _ => None,
            };
            Some(Key { icon, tint, first: spot == Spot::Drag, alpha, ..Key::word(key((spot, self.id)), area, said) })
        };
        spots(width, many, opens(&item.what)).into_iter().filter_map(make).collect()
    }

    /// What can be pressed here. The thing itself is there to be dragged.
    pub fn target(&self, item: &Item, width: f32, many: bool, x: f32, y: f32) -> Option<Target> {
        let (spot, area) = self.at(width, many, &item.what, x, y).filter(|s| s.0 != Spot::Body)?;
        let area = self.keys(item, width, many).iter().find(|k| k.id == key((spot, self.id))).map_or(area, |k| k.area);
        let round = if area.3 == HIGH { keys::ROUND } else { f32::MAX };
        Some(Target { round, own: spot == Spot::Drag, ..Target::new(area, (spot, self.id)) })
    }

    fn draw_body(&self, ui: &Ui, c: &Canvas, item: &Item, (x, y, w, h): Area) -> Result<()> {
        let middle = (x + w / 2.0, y + h / 2.0);
        let say = |text: &str| c.text.draw(c.dc, text, style(13.5, 520.0, Align::Center), (x, middle.1 - 10.0, w, 20.0), &c.white(0.5)?);
        if item.missing {
            return say(tr("This file is not there any more"));
        }
        match &self.look {
            Look::Loading => Ok(()),
            Look::Picture((pixels, side), size) => {
                // Never larger than it is, dot for dot.
                let (wide, high) = ((w - ROOM * 2.0) / size.0 as f32, (h - ROOM * 2.0) / size.1 as f32);
                let zoom = wide.min(high).min(1.0 / ui.scale);
                ui.gpu.rounded(c.dc, pixels, *side, middle, *side as f32 * zoom, 0.0)
            }
            Look::Icon((pixels, side)) => ui.gpu.rounded(c.dc, pixels, *side, middle, ICON.min(*side as f32), 0.0),
            Look::Text(text) if text.trim().is_empty() => say(tr("There is nothing in it")),
            Look::Text(text) => {
                let area = (x + BESIDE, y + MARGIN, w - BESIDE * 2.0, h - MARGIN * 2.0);
                c.text.page(c.dc, text, WORDS, area, self.from, &c.white(0.88)?)?;
                let seen = area.3 / self.long.max(1.0);
                if seen < 1.0 {
                    // Where in the text it is.
                    let long = (area.3 * seen).max(18.0);
                    let at = area.1 + (area.3 - long) * self.from / (self.long - area.3);
                    // Beside the arrow, which is in the middle of this side.
                    c.pill((x + w - 5.5, at, 3.0, long), &c.white(0.3)?);
                }
                Ok(())
            }
            Look::Link => {
                let Thing::Link { url, title } = &item.what else { return Ok(()) };
                draw_link(ui, c, url, item.thumb.as_ref(), (middle.0, y + 72.0))?;
                let (left, wide) = (x + 48.0, w - 96.0);
                let title = if title.is_empty() { item.what.name() } else { title.clone() };
                c.text.draw(c.dc, &title, style(15.0, 620.0, Align::Center), (left, y + 112.0, wide, 22.0), &c.white(0.95)?)?;
                c.text.wrap(c.dc, url, style(12.0, 480.0, Align::Center), (left, y + 138.0, wide, 62.0), &c.white(0.55)?)
            }
            Look::Nothing => say(tr("There is no preview of this")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::EXPANDED_WIDTH as W;

    #[test]
    fn it_fits_and_nothing_overlaps_but_the_arrows() {
        assert!(TALL < crate::window::CANVAS.1 - 40.0);
        for (many, opens) in [(true, true), (false, true), (true, false)] {
            let all = spots(W, many, opens);
            assert_eq!(all.len(), 6 + usize::from(many) * 2 + usize::from(opens));
            for (i, (spot, a)) in all.iter().enumerate() {
                assert!(a.0 >= 0.0 && a.0 + a.2 <= W && a.1 + a.3 <= TALL, "{spot:?}");
                for (other, b) in &all[i + 1..] {
                    let apart = a.0 + a.2 <= b.0 + 0.1 || b.0 + b.2 <= a.0 + 0.1 || a.1 + a.3 <= b.1 + 0.1 || b.1 + b.3 <= a.1 + 0.1;
                    let arrow = matches!(spot, Spot::Before | Spot::Next) && *other == Spot::Body;
                    assert!(apart || arrow, "{spot:?} {other:?}");
                }
            }
        }
    }

    #[test]
    fn a_long_text_scrolls_to_its_end_and_no_further() {
        let mut peek = Peek { long: BODY + 100.0, ..Peek::new(1) };
        assert!(!peek.scroll(-20.0));
        assert!(peek.scroll(1000.0) && !peek.scroll(10.0));
        assert_eq!(peek.from, 100.0 + MARGIN * 2.0);
        assert!(!Peek::new(1).scroll(50.0));
    }
}
