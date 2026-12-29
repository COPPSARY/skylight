//! What the user added to the closed bar, left of the music: an icon of their
//! own, the date and time, the battery, how many tasks are left, and the plugins
//! that are pinned. On a bar split round a camera, they are shared between its two sides.

use super::parts::{logo, tile, tinted};
use super::plugin::Pinned;
use super::shelf::BLUE;
use super::PILL;
use crate::island::state::Kind;
use crate::render::icons;
use crate::render::text::{style, Align, Style};
use crate::shape::Shape;
use crate::ui::{Canvas, Layer, Ui};
use windows::core::Result;

const EDGE: f32 = 14.0;
const BETWEEN: f32 = 11.0;
const PICTURE: f32 = 20.0;
const CELL: (f32, f32) = (24.0, 12.0);
const TICK: f32 = 15.0;
/// A plugin gets no more room than this for its value.
const VALUE: f32 = 76.0;
const TEXT: Style = style(13.5, 600.0, Align::Left);
const EMOJI: Style = style(16.0, 500.0, Align::Left);
const GREEN: (f32, f32, f32) = (0.19, 0.82, 0.35);
const RED: (f32, f32, f32) = (1.0, 0.27, 0.23);

#[derive(Clone, PartialEq, Debug)]
pub enum Part {
    /// An emoji or a few letters.
    Text(String),
    /// The user's picture, which the number tells apart from the one before.
    Picture(u64),
    Date(String),
    Time(String),
    Battery { level: u8, plugged: bool },
    Tasks(usize),
    /// The logo of a plugin with its short value, if it has any.
    Plugin(Pinned),
}

/// Room a part takes.
pub fn wide(ui: &Ui, part: &Part) -> Result<f32> {
    Ok(match part {
        Part::Text(text) => ui.text.width(text, EMOJI)?.ceil(),
        Part::Picture(_) => PICTURE,
        Part::Date(text) | Part::Time(text) => ui.text.width(text, TEXT)?.ceil(),
        Part::Battery { level, .. } => CELL.0 + 6.0 + ui.text.width(&format!("{level}%"), TEXT)?.ceil(),
        Part::Tasks(left) => TICK + 4.0 + ui.text.width(&left.to_string(), TEXT)?.ceil(),
        Part::Plugin(p) if p.value.is_empty() => PICTURE,
        Part::Plugin(p) => PICTURE + 5.0 + ui.text.width(&p.value, TEXT)?.ceil().min(VALUE),
    })
}

/// The card a part opens, if it has one.
fn leads(part: &Part) -> Option<Kind> {
    match part {
        Part::Date(_) => Some(Kind::Calendar),
        Part::Tasks(_) => Some(Kind::Todo),
        Part::Plugin(_) => Some(Kind::Plugin),
        _ => None,
    }
}

/// Room parts of these widths take side by side, with the air around them.
fn span(sizes: &[f32]) -> f32 {
    if sizes.is_empty() {
        0.0
    } else {
        EDGE * 2.0 + sizes.iter().sum::<f32>() + BETWEEN * (sizes.len() - 1) as f32
    }
}

/// How many of the parts go left of a camera, the rest going right of it, so
/// that the longer side is as short as it can be. The left gets the more.
pub fn halve(sizes: &[f32]) -> usize {
    let long = |n: usize| span(&sizes[..n]).max(span(&sizes[n..]));
    (0..=sizes.len()).rev().min_by(|a, b| long(*a).total_cmp(&long(*b))).unwrap_or(0)
}

/// How many of the parts, from the first, fit in this much room.
pub fn fit(sizes: &[f32], room: f32) -> usize {
    (0..=sizes.len()).rev().find(|n| span(&sizes[..*n]) <= room).unwrap_or(0)
}

pub struct Extras {
    layer: Layer,
    parts: Vec<Part>,
    /// Premultiplied BGRA of a square, and its side.
    picture: Option<(Vec<u8>, u32)>,
    pictures: u64,
    width: f32,
    /// The parts that open a card when clicked, each from where to where.
    links: Vec<(f32, f32, Kind, usize)>,
}

impl Extras {
    pub fn new(ui: &Ui, main: &Shape) -> Result<Self> {
        let layer = ui.layer((PILL, PILL), |_| Ok(()))?;
        main.content.Children()?.InsertAtTop(&layer.visual)?;
        Ok(Self { layer, parts: vec![], picture: None, pictures: 0, width: 0.0, links: vec![] })
    }

    pub fn set_picture(&mut self, picture: Option<(Vec<u8>, u32)>) {
        self.picture = picture;
        self.pictures += 1;
    }

    /// The part that stands for the picture, if there is one.
    pub fn picture(&self) -> Option<Part> {
        self.picture.as_ref().map(|_| Part::Picture(self.pictures))
    }

    /// Room it takes on the bar. Nothing when there is nothing to show.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// The card that belongs to the part at `x`, from its left edge.
    pub fn under(&self, x: f32) -> Option<Kind> {
        self.link(x).map(|l| l.2)
    }

    /// Which plugin is there, if one is.
    pub fn plugin(&self, x: f32) -> Option<&str> {
        match self.parts.get(self.link(x)?.3)? {
            Part::Plugin(p) => Some(&p.id),
            _ => None,
        }
    }

    fn link(&self, x: f32) -> Option<&(f32, f32, Kind, usize)> {
        self.links.iter().find(|l| (l.0..l.1).contains(&x))
    }

    /// Makes the next `set` draw, though nothing on it changed.
    pub fn stale(&mut self) {
        self.parts.clear();
    }

    /// Draws again if something on it changed.
    pub fn set(&mut self, ui: &Ui, parts: Vec<Part>) -> Result<()> {
        if parts == self.parts {
            return Ok(());
        }
        let mut sizes = vec![];
        for part in &parts {
            sizes.push(wide(ui, part)?);
        }
        self.parts = parts;
        self.width = span(&sizes);
        let mut x = EDGE;
        self.links.clear();
        for (n, (part, wide)) in self.parts.iter().zip(&sizes).enumerate() {
            if let Some(kind) = leads(part) {
                // Half the gap on each side counts too.
                self.links.push((x - BETWEEN / 2.0, x + wide + BETWEEN / 2.0, kind, n));
            }
            x += wide + BETWEEN;
        }
        if self.width == 0.0 {
            return Ok(());
        }
        self.layer.resize(ui, (self.width, PILL))?;
        let (parts, picture) = (&self.parts, &self.picture);
        self.layer.redraw(ui, |c| {
            let mut x = EDGE;
            for (part, wide) in parts.iter().zip(&sizes) {
                draw(ui, c, part, picture, (x, *wide))?;
                x += wide + BETWEEN;
            }
            Ok(())
        })
    }

    /// Puts it at canvas `x`, or takes it off the bar.
    pub fn arrange(&self, ui: &Ui, x: Option<f32>) -> Result<()> {
        if let Some(x) = x {
            ui.spring_v3(&self.layer.visual, "Offset", ui.v3((x, 0.0)))?;
        }
        self.layer.show(ui, x.is_some())
    }
}

fn draw(ui: &Ui, c: &Canvas, part: &Part, picture: &Option<(Vec<u8>, u32)>, (x, wide): (f32, f32)) -> Result<()> {
    let middle = PILL / 2.0;
    let write = |text: &str, s: Style, from: f32, room: f32| {
        c.text.draw(c.dc, text, s, (from, 0.0, room, PILL), &c.white(0.95)?)
    };
    match part {
        // A little more room than measured, so nothing is ever cut to dots.
        Part::Text(text) => write(text, EMOJI, x, wide + 4.0),
        Part::Date(text) | Part::Time(text) => write(text, TEXT, x, wide + 4.0),
        Part::Picture(_) => match picture {
            Some((pixels, side)) => ui.gpu.rounded(c.dc, pixels, *side, (x + PICTURE / 2.0, middle), PICTURE, 5.0),
            None => Ok(()),
        },
        Part::Battery { level, plugged } => {
            let tint = match (plugged, level) {
                (true, _) => GREEN,
                (false, 0..=20) => RED,
                _ => crate::theme::ink(),
            };
            let top = middle - CELL.1 / 2.0;
            // The case, its tip, and how full it is.
            c.card((x, top, CELL.0 - 3.0, CELL.1), 3.5, &c.white(0.25)?);
            c.card((x + CELL.0 - 2.0, middle - 2.5, 2.0, 5.0), 1.0, &c.white(0.4)?);
            let full = (CELL.0 - 7.0) * f32::from((*level).min(100)) / 100.0;
            c.card((x + 2.0, top + 2.0, full.max(2.0), CELL.1 - 4.0), 1.8, &c.color(tint, 1.0)?);
            write(&format!("{level}%"), TEXT, x + CELL.0 + 6.0, wide - CELL.0 - 2.0)
        }
        Part::Tasks(left) => {
            tinted(c, &icons::CHECK, (x + TICK / 2.0, middle), TICK, GREEN, 1.0)?;
            write(&left.to_string(), TEXT, x + TICK + 4.0, wide - TICK)
        }
        Part::Plugin(p) => {
            let at = (x + PICTURE / 2.0, middle);
            match &p.logo {
                Some(pixels) => logo(ui, c, pixels, at, PICTURE)?,
                None => tile(c, super::plugin::glyph(&p.icon), at, PICTURE)?,
            }
            if p.live {
                let corner = (at.0 + 8.0, at.1 + 8.0);
                c.disc(corner, 4.4, &c.color((0.0, 0.0, 0.0), 0.5)?);
                c.disc(corner, 3.2, &c.color(BLUE, 1.0)?);
            }
            // What may not be true any more is faint, as on its card.
            let area = (x + PICTURE + 5.0, 0.0, (wide - PICTURE - 1.0).max(0.0), PILL);
            c.text.draw(c.dc, &p.value, TEXT, area, &c.white(if p.old { 0.45 } else { 0.95 })?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_does_not_fit_is_left_out_from_the_end() {
        let sizes = [18.0, 48.0, 56.0, 66.0, 28.0];
        assert_eq!(fit(&sizes, span(&sizes)), 5);
        assert_eq!(fit(&sizes, span(&sizes) - 1.0), 4);
        assert_eq!(fit(&sizes, span(&sizes[..2])), 2);
        assert_eq!((fit(&sizes, 10.0), fit(&sizes, -50.0), fit(&[], -50.0)), (0, 0, 0));
    }

    #[test]
    fn the_date_and_the_tasks_lead_to_their_cards() {
        assert_eq!(leads(&Part::Date("Sat 26".into())), Some(Kind::Calendar));
        assert_eq!(leads(&Part::Tasks(3)), Some(Kind::Todo));
        assert_eq!(leads(&Part::Time("9:41".into())), None);
        assert_eq!(leads(&Part::Plugin(Pinned::default())), Some(Kind::Plugin));
    }

    #[test]
    fn round_a_camera_the_two_sides_come_out_as_even_as_they_can() {
        assert_eq!(halve(&[]), 0);
        // One thing alone goes left, where it is on a whole bar.
        assert_eq!(halve(&[20.0]), 1);
        assert_eq!(halve(&[20.0, 20.0]), 1);
        assert_eq!(halve(&[20.0, 20.0, 20.0]), 2);
        // An icon, the date, the time, the battery and the tasks.
        assert_eq!(halve(&[18.0, 48.0, 56.0, 66.0, 28.0]), 3);
        // The first is never sent right, so a picture stays where it is drawn.
        assert_eq!(halve(&[200.0, 10.0]), 1);
    }
}
