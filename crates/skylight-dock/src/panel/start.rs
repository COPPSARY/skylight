//! What Start shows before anything is typed: what is used often, files from lately,
//! and all apps. With the first letter it is the search.

use super::{Found, NOTE, PAD, TEXT};
use crate::motion::Rgb;
use crate::motion::Ui;
use crate::render::text::{style, Align, Style};
use crate::render::Canvas;
use windows::core::Result;

type Area = (f32, f32, f32, f32);

const COLUMNS: usize = 6;
const CELL: f32 = 92.0;
pub const PICTURE: f32 = 44.0;
const FILE: f32 = 46.0;
const SMALL: f32 = 26.0;
const TITLE: f32 = 34.0;
pub const FOOT: f32 = 50.0;
/// As high as it gets, if there is room for that.
const HIGH: f32 = 660.0;
const NAME: Style = style(12.0, 500.0, Align::Center);
const HEAD: Style = style(12.5, 640.0, Align::Left);

/// What can be started from here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    /// Used often, then files, then all apps.
    pub all: Vec<Found>,
    pub often: usize,
    pub files: usize,
}

#[derive(Clone, Debug, PartialEq)]
enum Band {
    Title(&'static str),
    Apps(usize, usize),
    Files(usize, usize),
}

impl Band {
    fn high(&self) -> f32 {
        match self { Band::Title(_) => TITLE, Band::Apps(..) => CELL, Band::Files(..) => FILE }
    }
}

pub struct Start {
    pub shelf: Shelf,
    /// In DIPs, with the field and the foot.
    pub high: f32,
    bands: Vec<Band>,
}

/// What the foot has, after everything else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Foot {
    User,
    Settings,
    Power,
}

const FEET: [Foot; 3] = [Foot::User, Foot::Settings, Foot::Power];

impl Start {
    /// `room` is how much there is above the dock.
    pub fn new(shelf: Shelf, room: f32) -> Self {
        let mut me = Self { shelf: Shelf::default(), high: room.min(HIGH), bands: vec![] };
        me.fill(shelf);
        me
    }

    pub fn fill(&mut self, shelf: Shelf) {
        let (often, files, n) = (shelf.often, shelf.often + shelf.files, shelf.all.len());
        let rows = |from: usize, to: usize, by: usize| (from..to).step_by(by).map(move |i| (i, (i + by).min(to)));
        self.bands.clear();
        for (title, from, to, app) in [("Used often", 0, often, true), ("Opened lately", often, files, false), ("All apps", files, n, true)] {
            if from < to {
                self.bands.push(Band::Title(title));
                self.bands.extend(rows(from, to, if app { COLUMNS } else { 2 }).map(|(a, b)| if app { Band::Apps(a, b) } else { Band::Files(a, b) }));
            }
        }
        self.shelf = shelf;
    }

    pub fn heights(&self) -> impl Iterator<Item = f32> + '_ {
        self.bands.iter().map(Band::high)
    }

    /// Where all of it is in the part that scrolls.
    pub fn places(&self, wide: f32) -> Vec<Area> {
        let (mut all, mut y) = (vec![], 0.0);
        for b in &self.bands {
            match b {
                Band::Apps(from, to) => all.extend((0..to - from).map(|i| (cell(wide, i).0, y, cell(wide, i).2, CELL))),
                Band::Files(from, to) => all.extend((0..to - from).map(|i| (i as f32 * wide / 2.0, y, wide / 2.0, FILE))),
                Band::Title(_) => {}
            }
            y += b.high();
        }
        all
    }

    /// Where the buttons at the lower end are, from the corner of the pane.
    pub fn feet(&self, wide: f32) -> [Area; 3] {
        let y = self.high - FOOT + 6.0;
        let side = FOOT - 12.0;
        [(PAD + 4.0, y, 220.0, side), (wide - PAD * 2.0 - 4.0 - side * 2.0, y, side, side), (wide - PAD - 4.0 - side, y, side, side)]
    }

    pub fn foot(&self, i: usize) -> Option<Foot> {
        FEET.get(i.checked_sub(self.shelf.all.len())?).copied()
    }

    pub fn paint_feet(&self, ui: &Ui, c: &Canvas, ink: Rgb, wide: f32) -> Result<()> {
        let (full, faint) = (c.color(ink, 0.9)?, c.color(ink, 0.13)?);
        c.card((PAD + 10.0, self.high - FOOT, wide - PAD * 2.0 - 20.0, 1.0), 0.0, &faint);
        for (what, (x, y, w, h)) in FEET.iter().zip(self.feet(wide)) {
            match what {
                Foot::User => {
                    ui.text.sign(c.dc, '\u{e77b}', 16.0, (x + 8.0, y, 24.0, h), &full)?;
                    let name = std::env::var("USERNAME").unwrap_or_default();
                    ui.text.draw(c.dc, &name, TEXT, (x + 42.0, y, w - 50.0, h), &full)?;
                }
                Foot::Settings => ui.text.sign(c.dc, '\u{e713}', 16.0, (x, y, w, h), &full)?,
                Foot::Power => ui.text.sign(c.dc, '\u{e7e8}', 16.0, (x, y, w, h), &full)?,
            }
        }
        Ok(())
    }

    pub fn paint(&self, ui: &Ui, c: &Canvas, ink: Rgb, i: usize, wide: f32, pictured: impl Fn(&str) -> bool) -> Result<()> {
        let (full, soft, faint) = (c.color(ink, 0.95)?, c.color(ink, 0.56)?, c.color(ink, 0.1)?);
        match &self.bands[i] {
            Band::Title(name) => ui.text.draw(c.dc, name, HEAD, (12.0, 6.0, 240.0, TITLE - 8.0), &soft)?,
            Band::Apps(from, to) => {
                for (n, f) in self.shelf.all[*from..*to].iter().enumerate() {
                    let (x, _, w, _) = cell(wide, n);
                    let (px, py, side, _) = picture(wide, n);
                    if !pictured(&f.id) {
                        c.card((px + 2.0, py + 2.0, side - 4.0, side - 4.0), 11.0, &faint);
                    }
                    ui.text.draw(c.dc, &f.name, NAME, (x + 5.0, 60.0, w - 10.0, 20.0), &full)?;
                }
            }
            Band::Files(from, to) => {
                for (n, f) in self.shelf.all[*from..*to].iter().enumerate() {
                    let x = n as f32 * wide / 2.0;
                    if !pictured(&f.id) {
                        ui.text.sign(c.dc, '\u{e8a5}', 18.0, (x + 12.0, 10.0, SMALL, SMALL), &soft)?;
                    }
                    let room = wide / 2.0 - 62.0;
                    ui.text.draw(c.dc, &f.name, TEXT, (x + 50.0, 5.0, room, 20.0), &full)?;
                    let place = f.id.rsplit_once('\\').map_or("", |p| p.0);
                    let place = place.rsplit('\\').next().unwrap_or_default();
                    ui.text.draw(c.dc, place, NOTE, (x + 50.0, 23.0, room, 17.0), &soft)?;
                }
            }
        }
        Ok(())
    }

    /// Where the pictures of a band go, and of what.
    pub fn pictures(&self, i: usize, wide: f32) -> Vec<(Area, &str)> {
        match self.bands.get(i) {
            Some(Band::Apps(from, to)) => self.shelf.all[*from..*to].iter().enumerate().map(|(n, f)| (picture(wide, n), f.id.as_str())).collect(),
            Some(Band::Files(from, to)) => {
                let at = |n: usize| (n as f32 * wide / 2.0 + 12.0, 10.0, SMALL, SMALL);
                self.shelf.all[*from..*to].iter().enumerate().map(|(n, f)| (at(n), f.id.as_str())).collect()
            }
            _ => vec![],
        }
    }

    /// What is in a band.
    pub fn band(&self, i: usize) -> &[Found] {
        match self.bands.get(i) {
            Some(Band::Apps(from, to) | Band::Files(from, to)) => &self.shelf.all[*from..*to],
            _ => &[],
        }
    }
}

fn cell(wide: f32, n: usize) -> Area {
    let w = wide / COLUMNS as f32;
    (n as f32 * w, 0.0, w, CELL)
}

fn picture(wide: f32, n: usize) -> Area {
    let (x, _, w, _) = cell(wide, n);
    (x + (w - PICTURE) / 2.0, 10.0, PICTURE, PICTURE)
}

/// Where an arrow key leads to: the nearest in that direction, of which what is
/// straight ahead counts most. Stays if there is none.
pub fn nearest(all: &[Area], from: Option<usize>, way: (i32, i32)) -> usize {
    let Some(at) = from.filter(|i| *i < all.len()) else {
        return if way.1 < 0 || way.0 < 0 { all.len().saturating_sub(1) } else { 0 };
    };
    let middle = |a: &Area| (a.0 + a.2 / 2.0, a.1 + a.3 / 2.0);
    let (x, y) = middle(&all[at]);
    let far = |a: &Area| {
        let (ax, ay) = middle(a);
        // Along the way, and off to its side.
        let (along, off) = if way.0 != 0 { ((ax - x) * way.0 as f32, (ay - y).abs()) } else { ((ay - y) * way.1 as f32, (ax - x).abs()) };
        // Left and right stay in the row.
        (along > 1.0 && (way.0 == 0 || off < 12.0)).then_some(along * 4.0 + off)
    };
    let next = all.iter().enumerate().filter_map(|(i, a)| Some((i, far(a)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0);
    // At the end of a row the next one begins.
    next.unwrap_or(match way { (1, _) => (at + 1).min(all.len() - 1), (-1, _) => at.saturating_sub(1), _ => at })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(often: usize, files: usize, apps: usize) -> Shelf {
        let one = |i: usize| Found { kind: if i >= often && i < often + files { "file" } else { "app" }.into(), name: i.to_string(), id: i.to_string() };
        Shelf { all: (0..often + files + apps).map(one).collect(), often, files }
    }

    #[test]
    fn everything_has_one_place() {
        for (often, files, apps) in [(0, 0, 0), (14, 4, 150), (0, 0, 9), (3, 1, 1), (12, 0, 70)] {
            let s = Start::new(shelf(often, files, apps), 1000.0);
            let p = s.places(668.0);
            assert_eq!(p.len(), often + files + apps);
            assert_eq!((0..s.bands.len()).map(|i| s.band(i).len()).sum::<usize>(), p.len());
            let tall: f32 = s.heights().sum();
            for (i, a) in p.iter().enumerate() {
                assert!(a.0 >= 0.0 && a.0 + a.2 <= 668.1 && a.1 + a.3 <= tall + 0.1);
                assert!(p[i + 1..].iter().all(|b| a.0 + a.2 <= b.0 + 0.1 || b.0 + b.2 <= a.0 + 0.1 || a.1 + a.3 <= b.1 + 0.1), "{i}");
            }
            assert_eq!((s.foot(p.len()), s.foot(p.len() + 2), s.foot(p.len() + 3)), (Some(Foot::User), Some(Foot::Power), None));
        }
    }

    #[test]
    fn it_never_needs_more_than_there_is() {
        assert_eq!(Start::new(shelf(1, 0, 1), 520.0).high, 520.0);
        assert_eq!(Start::new(shelf(1, 0, 1), 2000.0).high, HIGH);
    }

    #[test]
    fn arrows_reach_everything() {
        let s = Start::new(shelf(10, 3, 20), 1000.0);
        let all = s.places(668.0);
        assert_eq!((nearest(&all, None, (0, 1)), nearest(&all, Some(0), (1, 0)), nearest(&all, Some(5), (1, 0))), (0, 1, 6));
        assert_eq!((nearest(&all, Some(1), (0, 1)), nearest(&all, Some(8), (0, -1))), (7, 2));
        // From the short last row down to the files, and on to all apps.
        assert_eq!((nearest(&all, Some(7), (0, 1)), nearest(&all, Some(10), (0, 1)), nearest(&all, Some(12), (0, 1))), (10, 12, 14));
        let mut been = std::collections::HashSet::from([0]);
        let mut open = vec![0];
        while let Some(i) = open.pop() {
            for way in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                let to = nearest(&all, Some(i), way);
                if been.insert(to) {
                    open.push(to);
                }
            }
        }
        assert_eq!(been.len(), all.len());
    }
}
