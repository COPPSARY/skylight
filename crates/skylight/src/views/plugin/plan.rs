//! Where everything on the page of the plugins is. Only numbers, no drawing.

use crate::views::controls::SWITCH as TOGGLE;

/// A box: x, y, width and height.
pub type Area = (f32, f32, f32, f32);

pub const PAD: f32 = 20.0;
/// The row with the logos.
pub const ROW: (f32, f32) = (9.0, 36.0);
/// A logo with the air around it, and how high the light on it is.
pub const CELL: (f32, f32) = (34.0, 32.0);
/// The longest name beside a logo, and the room on its right.
const NAME: f32 = 124.0;
const AFTER: f32 = 10.0;
/// Between two logos.
const APART: f32 = 4.0;
/// Side of the pin and the gear.
pub const TOOL: f32 = 30.0;
/// Where the name of the plugin starts, below the logos, and its heights.
pub const HEAD: f32 = 52.0;
const LINES: (f32, f32) = (17.0, 25.0);
pub const HEADING: f32 = LINES.0 + LINES.1;
pub const FOOT: f32 = 16.0;
pub const BUTTON: f32 = 30.0;
pub const GAP: f32 = 8.0;
/// The page is never higher. What is longer scrolls, between the heading and the buttons.
pub const MOST: f32 = 384.0;
/// Light around the words of an alarm.
pub const ALARM: f32 = 9.0;
/// Heights of controls, with the air below them.
const CHOICE: (f32, f32) = (32.0, 10.0);
const SLIDE: (f32, f32) = (30.0, 6.0);
const SWITCH: (f32, f32) = (32.0, 4.0);
const TILE: (f32, f32) = (46.0, 10.0);
const ITEM: (f32, f32) = (32.0, 2.0);
/// Room for the value of a slider.
pub const VALUE: f32 = 58.0;

/// A control as far as its size goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Whether it has a label, and how wide each option would like to be.
    Choice(bool, Vec<f32>),
    /// Whether it has a label.
    Slide(bool),
    Switch,
    Tiles(usize),
    List(usize),
}

/// What there is to place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Need {
    pub width: f32,
    /// How wide each name is, and which one is on show.
    pub names: Vec<f32>,
    pub now: usize,
    /// Of the words that tell what is wrong. 0 for none.
    pub alarm: f32,
    pub text: bool,
    pub lines: usize,
    pub controls: Vec<Shape>,
    pub progress: bool,
    pub long: f32,
    /// How wide each button would like to be.
    pub buttons: Vec<f32>,
}

/// A control on the sheet that scrolls.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    Choice { label: Option<Area>, track: Area, options: Vec<Area> },
    Slide { label: Option<Area>, track: Area, value: Area },
    Switch { all: Area, label: Area, toggle: Area },
    Tiles(Vec<Area>),
    List(Vec<Area>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Where the logos are seen. Each is somewhere on a strip that starts `from` left of it.
    pub row: Area,
    pub cells: Vec<Area>,
    /// Those with their name beside them.
    pub named: Vec<bool>,
    pub from: f32,
    pub tools: [Area; 2],
    pub name: Area,
    pub title: Area,
    /// Where the sheet is seen, and how long it is. The rest is on that sheet, from its top.
    pub body: Area,
    pub long: f32,
    pub alarm: Option<Area>,
    pub text: Option<Area>,
    pub lines: Vec<Area>,
    pub controls: Vec<Spot>,
    pub progress: Option<Area>,
    pub words: Option<Area>,
    pub buttons: Vec<Area>,
    pub tall: f32,
}

pub fn inside(a: Area, x: f32, y: f32) -> bool {
    (a.0..a.0 + a.2).contains(&x) && (a.1..a.1 + a.3).contains(&y)
}

/// The logos in this much room: all with their names if they fit, or else only the one
/// on show. Gives where the strip starts so that this one is seen.
fn cells(names: &[f32], now: usize, room: f32) -> (Vec<Area>, Vec<bool>, f32) {
    let named = |n: usize| CELL.0 + names[n].min(NAME) + AFTER;
    let air = APART * names.len().saturating_sub(1) as f32;
    let all = (0..names.len()).map(named).sum::<f32>() + air <= room;
    let with: Vec<bool> = (0..names.len()).map(|n| all || n == now).collect();
    let mut x = 0.0;
    let cells: Vec<Area> = with.iter().enumerate().map(|(n, with)| {
        let w = if *with { named(n) } else { CELL.0 };
        x += w + APART;
        (x - w - APART, (ROW.1 - CELL.1) / 2.0, w, CELL.1)
    }).collect();
    let long = (x - APART).max(0.0);
    let middle = cells.get(now).map_or(0.0, |c| c.0 + c.2 / 2.0);
    (cells, with, (middle - room / 2.0).clamp(0.0, (long - room).max(0.0)))
}

/// Side by side from `x`, as wide as each would like, or all less if they do not fit.
fn share(wish: &[f32], x: f32, room: f32, gap: f32) -> Vec<(f32, f32)> {
    let room = room - gap * wish.len().saturating_sub(1) as f32;
    let part = (room / wish.iter().sum::<f32>().max(1.0)).min(1.0);
    let mut x = x;
    wish.iter().map(|w| { x += w * part + gap; (x - w * part - gap, w * part) }).collect()
}

fn control(shape: &Shape, y: f32, wide: f32) -> (Spot, f32) {
    let right = PAD + wide;
    let half = wide * 0.38;
    match shape {
        Shape::Choice(labelled, wish) => {
            let (h, air) = CHOICE;
            let label = labelled.then_some((PAD, y, half, h));
            // Alone it takes all the room, each option the same.
            let (from, options) = if *labelled {
                let room = wide - half - GAP;
                let all = wish.iter().sum::<f32>().min(room);
                (right - all, share(wish, right - all, all, 0.0))
            } else {
                (PAD, share(&vec![wide / wish.len() as f32; wish.len()], PAD, wide, 0.0))
            };
            let options = options.into_iter().map(|(x, w)| (x, y, w, h)).collect();
            (Spot::Choice { label, track: (from, y, right - from, h), options }, h + air)
        }
        Shape::Slide(labelled) => {
            let (h, air) = SLIDE;
            let from = if *labelled { PAD + half + GAP } else { PAD };
            let label = labelled.then_some((PAD, y, half, h));
            let track = (from, y, right - VALUE - from, h);
            (Spot::Slide { label, track, value: (right - VALUE, y, VALUE, h) }, h + air)
        }
        Shape::Switch => {
            let (h, air) = SWITCH;
            let toggle = (right - TOGGLE.0, y + (h - TOGGLE.1) / 2.0, TOGGLE.0, TOGGLE.1);
            (Spot::Switch { all: (PAD - 8.0, y, wide + 16.0, h), label: (PAD, y, wide - TOGGLE.0 - GAP, h), toggle }, h + air)
        }
        Shape::Tiles(count) => {
            let (h, air) = TILE;
            let w = (wide - GAP * (count - 1) as f32) / *count as f32;
            (Spot::Tiles((0..*count).map(|n| (PAD + (w + GAP) * n as f32, y, w, h)).collect()), h + air)
        }
        Shape::List(count) => {
            let (h, air) = ITEM;
            let rows = (0..*count).map(|n| (PAD - 8.0, y + (h + air) * n as f32, wide + 16.0, h)).collect();
            (Spot::List(rows), (h + air) * *count as f32 + 6.0)
        }
    }
}

pub fn plan(need: &Need) -> Plan {
    let wide = need.width - PAD * 2.0;
    let right = PAD + wide;
    let tools = [right - TOOL * 2.0 - 2.0, right - TOOL].map(|x| (x + 4.0, ROW.0 + (ROW.1 - TOOL) / 2.0, TOOL, TOOL));
    let row = (PAD - 6.0, ROW.0, tools[0].0 - GAP - (PAD - 6.0), ROW.1);
    let (cells, named, from) = cells(&need.names, need.now, row.2);
    let name = (PAD, HEAD, wide, LINES.0);
    let title = (PAD, HEAD + LINES.0, wide, LINES.1);

    // What scrolls, from its own top.
    let mut y = 0.0;
    let mut take = |tall: f32, air: f32| {
        y += tall + air;
        (PAD, y - tall - air, wide, tall)
    };
    let alarm = (need.alarm > 0.0).then(|| take(need.alarm + ALARM * 2.0, 8.0));
    let text = need.text.then(|| take(21.0, 0.0));
    let lines: Vec<Area> = (0..need.lines).map(|_| take(19.0, 0.0)).collect();
    if (text.is_some() || !lines.is_empty()) && !need.controls.is_empty() {
        take(0.0, 8.0);
    }
    let controls = need.controls.iter().map(|shape| {
        let top = take(0.0, 0.0).1;
        let (spot, tall) = control(shape, top, wide);
        take(tall, 0.0);
        spot
    }).collect();
    let progress = need.progress.then(|| {
        take(0.0, 6.0);
        take(8.0, 6.0)
    });
    let words = (need.long > 0.0).then(|| {
        take(0.0, 5.0);
        take(need.long.ceil(), 0.0)
    });
    let mut long = take(0.0, 0.0).1;

    let top = HEAD + HEADING + if long > 0.0 { 3.0 } else { 0.0 };
    let mut foot = FOOT;
    if need.buttons.is_empty() {
        if long > MOST - top - foot {
            // It goes on to the very edge, so nobody takes what is seen for all of it.
            (long, foot) = (long + foot, 0.0);
        }
    } else {
        foot += BUTTON + 10.0;
    }
    let seen = long.min(MOST - top - foot);
    let mut end = top + seen;
    let mut buttons = vec![];
    if !need.buttons.is_empty() {
        end += 10.0;
        let all = share(&need.buttons, PAD, wide, GAP);
        buttons = all.into_iter().map(|(x, w)| (x, end, w, BUTTON)).collect();
        end += BUTTON;
        foot = FOOT;
    }
    Plan {
        row, cells, named, from, tools, name, title,
        body: (0.0, top, need.width, seen), long,
        alarm, text, lines, controls, progress, words, buttons,
        tall: end + foot,
    }
}

impl Plan {
    /// Where a logo is on the page now, as far as it is seen.
    pub fn logo(&self, at: usize) -> Option<Area> {
        let c = self.cells.get(at)?;
        let x = self.row.0 + c.0 - self.from;
        let (left, right) = (x.max(self.row.0), (x + c.2).min(self.row.0 + self.row.2));
        (right - left > 8.0).then_some((left, self.row.1 + c.1, right - left, c.3))
    }

    /// The same for something on the sheet, which is scrolled this far down.
    pub fn seen(&self, (x, y, w, h): Area, down: f32) -> Option<Area> {
        let y = y + self.body.1 - down;
        let (top, end) = (y.max(self.body.1), (y + h).min(self.body.1 + self.body.3));
        (end - top > 4.0).then_some((x, top, w, end - top))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every() -> Vec<Need> {
        let shapes = [
            Shape::Choice(false, vec![60.0, 90.0, 50.0]), Shape::Choice(true, vec![200.0; 4]), Shape::Slide(true), Shape::Slide(false),
            Shape::Switch, Shape::Tiles(4), Shape::Tiles(1), Shape::List(20),
        ];
        let mut all = vec![];
        for width in [310.0, 460.0, 700.0] {
            for count in [1, 2, 3, 8, 20] {
                for now in [0, count / 2, count - 1] {
                    // Every control alone, some together, and none.
                    let some = (0..shapes.len()).map(|n| vec![shapes[n].clone()]).chain([vec![], shapes[..6].to_vec(), shapes[2..].to_vec()]);
                    for (n, controls) in some.enumerate() {
                        let much = n % 2 == 0;
                        all.push(Need {
                            width, names: vec![if much { 200.0 } else { 40.0 }; count], now, controls,
                            alarm: if n % 3 == 0 { 36.0 } else { 0.0 }, text: much, lines: n % 3, progress: n % 4 == 0,
                            long: [0.0, 40.0, 3000.0][n % 3], buttons: vec![if much { 260.0 } else { 70.0 }; n % 5],
                        });
                    }
                }
            }
        }
        all
    }

    /// Everything on the sheet, from the top.
    fn sheet(p: &Plan) -> Vec<Area> {
        let mut all: Vec<Area> = p.alarm.into_iter().chain(p.text).chain(p.lines.iter().copied()).collect();
        for c in &p.controls {
            match c {
                Spot::Choice { label, options, .. } => all.extend(label.iter().chain(options)),
                Spot::Slide { label, track, value } => all.extend(label.iter().chain([track, value])),
                Spot::Switch { label, toggle, .. } => all.extend([*label, *toggle]),
                Spot::Tiles(tiles) => all.extend(tiles),
                Spot::List(rows) => all.extend(rows),
            }
        }
        all.extend(p.progress.into_iter().chain(p.words));
        all
    }

    fn apart(a: Area, b: Area) -> bool {
        a.0 + a.2 <= b.0 + 0.1 || b.0 + b.2 <= a.0 + 0.1 || a.1 + a.3 <= b.1 + 0.1 || b.1 + b.3 <= a.1 + 0.1
    }

    #[test]
    fn nothing_overlaps_or_sticks_out() {
        for need in every() {
            let p = plan(&need);
            let all = sheet(&p);
            for (n, a) in all.iter().enumerate() {
                assert!(a.0 >= PAD - 8.1 && a.0 + a.2 <= need.width - PAD + 8.1 && a.1 >= 0.0 && a.1 + a.3 <= p.long + 0.1, "{a:?} {need:?}");
                assert!(a.2 > 10.0 && a.3 > 0.0, "{a:?} {need:?}");
                all[n + 1..].iter().for_each(|b| assert!(apart(*a, *b), "{a:?} {b:?} {need:?}"));
            }
            // The page itself: the logos, both tools, the heading, the sheet and the buttons.
            let page: Vec<Area> = [p.row, p.tools[0], p.tools[1], p.name, p.title, p.body].into_iter().chain(p.buttons.iter().copied()).collect();
            for (n, a) in page.iter().enumerate() {
                assert!(a.0 >= 0.0 && a.0 + a.2 <= need.width + 0.1 && a.1 + a.3 <= p.tall + 0.1, "{a:?} {need:?}");
                page[n + 1..].iter().for_each(|b| assert!(apart(*a, *b), "{a:?} {b:?} {need:?}"));
            }
            assert_eq!(p.buttons.len(), need.buttons.len());
            assert_eq!(p.controls.len(), need.controls.len());
        }
    }

    #[test]
    fn a_long_one_scrolls_and_is_never_higher_than_the_window() {
        for need in every() {
            let p = plan(&need);
            assert!(p.tall <= MOST + 0.1, "{} {need:?}", p.tall);
            // It only scrolls when it has to, and then there is enough to see.
            if p.long > p.body.3 {
                assert!(p.tall > MOST - 0.1 && p.body.3 > 200.0);
            }
        }
    }

    #[test]
    fn the_one_on_show_is_always_in_sight() {
        for need in every() {
            let p = plan(&need);
            let seen = p.logo(need.now).unwrap();
            assert!((seen.2 - p.cells[need.now].2).abs() < 0.1, "{seen:?} {need:?}");
            assert!(p.named[need.now]);
            // Whatever is clicked is within the row.
            (0..need.names.len()).filter_map(|n| p.logo(n)).for_each(|a| assert!(a.0 >= p.row.0 - 0.1 && a.0 + a.2 <= p.row.0 + p.row.2 + 0.1));
        }
        let few = plan(&Need { width: 460.0, names: vec![40.0; 3], ..Default::default() });
        assert!(few.named.iter().all(|n| *n) && few.from == 0.0);
        let many = plan(&Need { width: 460.0, names: vec![90.0; 20], now: 19, ..Default::default() });
        assert!(many.named.iter().filter(|n| **n).count() == 1 && many.from > 0.0 && many.logo(0).is_none());
    }

    #[test]
    fn what_is_scrolled_away_cannot_be_clicked() {
        let p = plan(&Need { width: 460.0, names: vec![40.0], controls: vec![Shape::List(20)], ..Default::default() });
        let Spot::List(rows) = &p.controls[0] else { panic!() };
        assert!(p.seen(rows[0], 0.0).is_some() && p.seen(rows[19], 0.0).is_none());
        let end = p.long - p.body.3;
        assert!(p.seen(rows[0], end).is_none() && p.seen(rows[19], end).is_some());
        // Half of one that is seen counts, and only as far as it is.
        let half = p.seen(rows[0], 16.0).unwrap();
        assert!((half.1, half.3) == (p.body.1, 16.0));
    }
}
