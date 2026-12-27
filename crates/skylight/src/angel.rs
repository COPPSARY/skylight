//! The Angel theme's shape: a little pixel wing at each side of the island, and
//! a pearly white inside.

use crate::theme::rgb;
use crate::angel_word;
use crate::ui::{Canvas, Ui};
use std::cell::Cell;
use windows::core::Result;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

type Point = (f32, f32);
type Ink = (f32, f32, f32);

/// A wing's picture, and where in it the island's upper corner is.
const WING: Point = (78.0, 84.0);
const ROOT: Point = (17.0, 2.0);
/// The size of the wings, open and closed.
const OPEN: f32 = 1.0;
const CLOSED: f32 = 0.45;

/// How far the wings stick out from the sides.
pub fn reach(open: bool) -> f32 {
    58.0 * if open { OPEN } else { CLOSED }
}
/// The word's picture.
const WORD: Point = (330.0, 180.0);
/// The pearl, more than the largest island.
const SHEET: Point = (840.0, 440.0);

/// A wing is these, each from one circle to another, as `(x, y, radius)`. The
/// first is the long feather, on top. They are those of a wing 315 wide, whose
/// island's side is at 65.
const FEATHERS: [[Ink; 2]; 5] = [
    [(270.0, 44.0, 45.0), (165.0, 165.0, 68.0)],
    [(165.0, 165.0, 68.0), (68.0, 235.0, 60.0)],
    [(262.0, 207.0, 34.0), (95.0, 242.0, 55.0)],
    [(220.0, 265.0, 34.0), (95.0, 255.0, 55.0)],
    [(148.0, 308.0, 34.0), (75.0, 255.0, 58.0)],
];

/// How deep inside a feather a point is, or less than nothing outside it.
fn depth((x, y): Point, [from, to]: [Ink; 2]) -> f32 {
    (0..=12).fold(f32::MIN, |deep, i| {
        let t = i as f32 / 12.0;
        let at = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        deep.max(from.2 + (to.2 - from.2) * t - (x - at.0).hypot(y - at.1))
    })
}

/// Draws a wing in square dots, spreading to the right of the island's upper
/// corner at `(x, y)`, or with `way` of -1 to the left.
pub fn wing(c: &Canvas, (x, y): Point, way: f32, size: f32, line: Ink) -> Result<()> {
    let shade = |part: f32| (1.0 + (line.0 - 1.0) * part, 1.0 + (line.1 - 1.0) * part, 1.0 + (line.2 - 1.0) * part);
    let [edge, rim, low, top] = [c.color(line, 1.0)?, c.color(shade(0.45), 1.0)?, c.color(shade(0.2), 1.0)?, c.color((1.0, 1.0, 1.0), 1.0)?];
    let dot = (2.0 * size).max(1.0);
    // One of those 315 across, in points.
    let unit = 0.23 * size;
    // A dot, in those.
    let step = dot / unit;
    let curl: Vec<Point> = (0..60).map(|i| {
        let turn = i as f32 / 60.0 * 2.2 * std::f32::consts::PI;
        let radius = 6.0 + turn * 6.5;
        (74.0 + radius * turn.cos(), 250.0 + radius * turn.sin())
    }).collect();
    let (across, down) = ((315.0 / step) as usize + 2, (345.0 / step) as usize + 2);
    for row in 0..down {
        for column in 0..across {
            let at = ((column as f32 + 0.5) * step, (row as f32 + 0.5) * step);
            let deep = FEATHERS.iter().fold(f32::MIN, |d, f| d.max(depth(at, *f)));
            if deep < 0.0 {
                continue;
            }
            let brush = if deep < step {
                &edge
            } else if deep < step * 2.6 || curl.iter().any(|p| (at.0 - p.0).hypot(at.1 - p.1) < step * 0.65) {
                &rim
            } else if FEATHERS[..2].iter().any(|f| depth(at, *f) > 0.0) {
                &top
            } else {
                &low
            };
            let out = (at.0 - 65.0) * unit;
            let left = if way > 0.0 { x + out } else { x - out - dot };
            // A little over, so that no seams show between dots.
            c.card((left, y + at.1 * unit - dot / 2.0, dot + 0.25, dot + 0.25), 0.0, brush);
        }
    }
    Ok(())
}

/// A soft sheen of pearl over a box, warm and cool in turn, each about `step`
/// from the next. Only on a light `fill`, as writing has to stay clear on it.
pub fn pearl(c: &Canvas, (x, y, w, h): (f32, f32, f32, f32), step: f32, fill: Ink) -> Result<()> {
    const TINTS: [Ink; 4] = [(0.89, 0.91, 0.95), (1.0, 1.0, 1.0), (0.95, 0.93, 0.91), (1.0, 1.0, 1.0)];
    if !light(fill) {
        return Ok(());
    }
    let (across, down) = ((w / step) as usize + 1, (h / step * 1.5) as usize + 1);
    for row in 0..down {
        for i in 0..across {
            let shift = if row % 2 == 0 { 0.1 } else { 0.6 };
            let at = (x + (i as f32 + shift) * step, y + row as f32 * step / 1.5);
            let tint = c.color(TINTS[(i + row) % TINTS.len()], 0.07)?;
            for ring in 1..=14 {
                c.disc(at, step * 0.75 * ring as f32 / 14.0, &tint);
            }
        }
    }
    Ok(())
}

fn light(fill: Ink) -> bool {
    fill.0 + fill.1 + fill.2 >= 2.4
}

/// "Angel" in script, drawn in square dots like the wings, `wide` across and
/// with its middle at `(x, y)`. Paler than they are, as writing goes over it.
pub fn word(c: &Canvas, (x, y): Point, wide: f32, line: Ink) -> Result<()> {
    let shade = |part: f32| (1.0 + (line.0 - 1.0) * part, 1.0 + (line.1 - 1.0) * part, 1.0 + (line.2 - 1.0) * part);
    let [edge, rim, low, top] = [c.color(shade(0.6), 1.0)?, c.color(shade(0.32), 1.0)?, c.color(shade(0.16), 1.0)?, c.color((1.0, 1.0, 1.0), 1.0)?];
    let dots: Vec<&[u8]> = angel_word::DOTS.iter().map(|row| row.as_bytes()).collect();
    let (across, down) = (dots[0].len() as i32, dots.len() as i32);
    let on = |column: i32, row: i32| (0..down).contains(&row) && (0..across).contains(&column) && dots[row as usize][column as usize] == b'#';
    let dot = wide / across as f32;
    let (left, up) = (x - wide / 2.0, y - down as f32 * dot / 2.0);
    for row in 0..down {
        for column in (0..across).filter(|&column| on(column, row)) {
            let open = |far: i32| [(far, 0), (-far, 0), (0, far), (0, -far)].iter().any(|&(i, j)| !on(column + i, row + j));
            let brush = if open(1) {
                &edge
            } else if open(2) {
                &rim
            } else if row < down / 2 {
                &top
            } else {
                &low
            };
            c.card((left + column as f32 * dot, up + row as f32 * dot, dot + 0.25, dot + 0.25), 0.0, brush);
        }
    }
    Ok(())
}

/// What a task is ticked with: a halo, which gives way to a heart with wings.
const HALO: [&str; 9] = [
    "....#####....",
    "..##ooooo##..",
    ".#oo#####oo#.",
    "#o##.....##o#",
    "#o#.......#o#",
    "#o##.....##o#",
    ".#oo#####oo#.",
    "..##ooooo##..",
    "....#####....",
];
const HEART: [&str; 9] = [
    "......##.##......",
    ".....#hh#hh#.....",
    "##...#hhhhh#...##",
    "#w#..#hhhhh#..#w#",
    "#ww#..#hhh#..#ww#",
    "#www#..#h#..#www#",
    ".#www#..#..#www#.",
    "..###.......###..",
    ".................",
];

/// Draws one of the two with its middle at `(x, y)`, in square dots like the
/// wings.
pub fn mark(c: &Canvas, (x, y): Point, done: bool, line: Ink) -> Result<()> {
    let shade = |part: f32| (1.0 + (line.0 - 1.0) * part, 1.0 + (line.1 - 1.0) * part, 1.0 + (line.2 - 1.0) * part);
    let [edge, rim, full, white] = [c.color(line, 1.0)?, c.color(shade(0.45), 1.0)?, c.color(shade(0.75), 1.0)?, c.color((1.0, 1.0, 1.0), 1.0)?];
    let rows: &[&str] = if done { &HEART } else { &HALO };
    let dot = 1.5;
    let (left, top) = (x - rows[0].len() as f32 * dot / 2.0, y - rows.len() as f32 * dot / 2.0);
    for (row, cells) in rows.iter().enumerate() {
        for (column, cell) in cells.bytes().enumerate() {
            let brush = match cell {
                b'#' => &edge,
                b'o' => &rim,
                b'h' => &full,
                b'w' => &white,
                _ => continue,
            };
            c.card((left + column as f32 * dot, top + row as f32 * dot, dot + 0.2, dot + 0.2), 0.0, brush);
        }
    }
    Ok(())
}

pub struct Angel {
    /// Go over the outline, and are kept at the upper left and right.
    pub corners: [ContainerVisual; 2],
    /// The rest stays inside the island.
    pub inside: ContainerVisual,
    /// Has to be kept at the top, in the middle.
    pub middle: ContainerVisual,
    /// Has to be kept in the middle of the island.
    pub heart: ContainerVisual,
    /// Two layers of wings and script word so line colour changes cross-fade.
    wings: [[SpriteVisual; 2]; 2],
    words: [SpriteVisual; 2],
    /// Line-tinted brushes: `[open_left, open_right, small_left, small_right, name]`.
    pictures: [[CompositionSurfaceBrush; 5]; 2],
    sky: CompositionSurfaceBrush,
    active: Cell<usize>,
    colours: Cell<[[u8; 3]; 2]>,
    /// Whether the island is open, once that is known.
    open: Option<bool>,
}

fn paint_line(ui: &Ui, [left, right, small_left, small_right, name]: &[CompositionSurfaceBrush; 5], [fill, line]: [[u8; 3]; 2]) -> Result<()> {
    let (fill, line) = (rgb(fill), rgb(line));
    let draw = |on: &CompositionSurfaceBrush, size: Point, what: &dyn Fn(&Canvas) -> Result<()>| {
        on.SetSurface(&ui.gpu.surface(size, ui.scale, |dc| what(&Canvas { dc, text: &ui.text }))?)
    };
    for (on, way, size) in [(left, -1.0, OPEN), (right, 1.0, OPEN), (small_left, -1.0, CLOSED), (small_right, 1.0, CLOSED)] {
        let root = if way < 0.0 { WING.0 - ROOT.0 } else { ROOT.0 };
        draw(on, WING, &|c| wing(c, (root, ROOT.1), way, size, line))?;
    }
    // A dark island is left plain.
    draw(name, WORD, &|c| if light(fill) { word(c, (WORD.0 / 2.0, WORD.1 / 2.0), 300.0, line) } else { Ok(()) })
}

fn paint_sky(ui: &Ui, sky: &CompositionSurfaceBrush, fill: [u8; 3]) -> Result<()> {
    let fill = rgb(fill);
    sky.SetSurface(&ui.gpu.surface(SHEET, ui.scale, |dc| pearl(&Canvas { dc, text: &ui.text }, (0.0, 0.0, SHEET.0, SHEET.1), 130.0, fill))?)
}

fn fade_visual(ui: &Ui, visual: &SpriteVisual, to: f32, ms: Option<u64>) -> Result<()> {
    match ms {
        Some(time) => ui.ease(visual, "Opacity", to, time),
        None => {
            visual.StopAnimation(&"Opacity".into())?;
            visual.SetOpacity(to)
        }
    }
}

impl Angel {
    /// `colours` are those of the island and of its outline.
    pub fn new(ui: &Ui, colours: [[u8; 3]; 2]) -> Result<Self> {
        let c = &ui.c;
        let brush = || c.CreateSurfaceBrush();
        let pictures = [
            [brush()?, brush()?, brush()?, brush()?, brush()?],
            [brush()?, brush()?, brush()?, brush()?, brush()?],
        ];
        let sky_brush = brush()?;
        paint_line(ui, &pictures[0], colours)?;
        paint_sky(ui, &sky_brush, colours[0])?;
        let picture = |size: Point, brush: &CompositionSurfaceBrush, opacity: f32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetSize(ui.v2(size))?;
            v.SetBrush(brush)?;
            v.SetOpacity(opacity)?;
            Ok(v)
        };
        let part = || c.CreateContainerVisual();
        let (left, right, inside, middle, heart) = (part()?, part()?, part()?, part()?, part()?);
        inside.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        let hung = |on: &ContainerVisual, brush, root: f32, opacity: f32| -> Result<SpriteVisual> {
            let v = picture(WING, brush, opacity)?;
            v.SetCenterPoint(ui.v3((root, ROOT.1)))?;
            v.SetOffset(ui.v3((-root, -ROOT.1)))?;
            on.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let wings0 = [hung(&left, &pictures[0][0], WING.0 - ROOT.0, 1.0)?, hung(&right, &pictures[0][1], ROOT.0, 1.0)?];
        let wings1 = [hung(&left, &pictures[1][0], WING.0 - ROOT.0, 0.0)?, hung(&right, &pictures[1][1], ROOT.0, 0.0)?];
        let sky = picture(SHEET, &sky_brush, 1.0)?;
        sky.SetOffset(ui.v3((-SHEET.0 / 2.0, 0.0)))?;
        middle.Children()?.InsertAtTop(&sky)?;
        let name0 = picture(WORD, &pictures[0][4], 1.0)?;
        let name1 = picture(WORD, &pictures[1][4], 0.0)?;
        for name in [&name0, &name1] {
            name.SetOffset(ui.v3((-WORD.0 / 2.0, -WORD.1 / 2.0)))?;
            heart.Children()?.InsertAtTop(name)?;
        }
        heart.SetOpacity(0.0)?;
        for on in [&middle, &heart] {
            inside.Children()?.InsertAtTop(on)?;
        }
        Ok(Self {
            corners: [left, right],
            inside,
            middle,
            heart,
            wings: [wings0, wings1],
            words: [name0, name1],
            pictures,
            sky: sky_brush,
            active: Cell::new(0),
            colours: Cell::new(colours),
            open: None,
        })
    }

    pub fn recolour(&self, ui: &Ui, to: [[u8; 3]; 2], fade_ms: Option<u64>) -> Result<()> {
        let prev = self.colours.replace(to);
        if prev == to {
            return Ok(());
        }
        let fill_changed = prev[0] != to[0];
        if fill_changed {
            paint_sky(ui, &self.sky, to[0])?;
        }
        let fade = fade_ms.filter(|_| ui.motion && !fill_changed);
        let old = self.active.get();
        if let Some(time) = fade {
            let next = 1 - old;
            paint_line(ui, &self.pictures[next], to)?;
            self.active.set(next);
            for v in self.wings[next].iter().chain(std::iter::once(&self.words[next])) {
                fade_visual(ui, v, 0.0, None)?;
                fade_visual(ui, v, 1.0, Some(time))?;
            }
            for v in self.wings[old].iter().chain(std::iter::once(&self.words[old])) {
                fade_visual(ui, v, 0.0, Some(time))?;
            }
        } else {
            paint_line(ui, &self.pictures[old], to)?;
            for v in self.wings[old].iter().chain(std::iter::once(&self.words[old])) {
                fade_visual(ui, v, 1.0, None)?;
            }
            for v in self.wings[1 - old].iter().chain(std::iter::once(&self.words[1 - old])) {
                fade_visual(ui, v, 0.0, None)?;
            }
        }
        Ok(())
    }

    /// Updates only the pearl sheen fill when `theme.tint` changes without
    /// affecting an in-flight outline/wing cross-fade.
    pub fn recolour_fill(&self, ui: &Ui, fill: [u8; 3]) -> Result<()> {
        let mut now = self.colours.get();
        if now[0] == fill {
            return Ok(());
        }
        now[0] = fill;
        self.colours.set(now);
        let active = self.active.get();
        paint_sky(ui, &self.sky, fill)?;
        paint_line(ui, &self.pictures[active], now)?;
        for v in self.wings[active].iter().chain(std::iter::once(&self.words[active])) {
            fade_visual(ui, v, 1.0, None)?;
        }
        for v in self.wings[1 - active].iter().chain(std::iter::once(&self.words[1 - active])) {
            fade_visual(ui, v, 0.0, None)?;
        }
        Ok(())
    }

    /// The wings grow and the word shows when the island opens.
    pub fn fit(&mut self, ui: &Ui, open: bool) -> Result<()> {
        if self.open == Some(open) {
            return Ok(());
        }
        let first = self.open.replace(open).is_none();
        // Each size has its own pictures, so that the outline stays as wide as
        // the island's. It starts at the size of the other and grows or shrinks.
        let (size, from, these) = if open { (OPEN, CLOSED, 0) } else { (CLOSED, OPEN, 2) };
        let ratio = from / size;
        for slot in 0..2 {
            for (i, wing) in self.wings[slot].iter().enumerate() {
                wing.SetBrush(&self.pictures[slot][these + i])?;
                if first || !ui.motion {
                    wing.SetScale(Vector3 { x: 1.0, y: 1.0, z: 1.0 })?;
                } else {
                    wing.SetScale(Vector3 { x: ratio, y: ratio, z: 1.0 })?;
                    ui.spring_v3(wing, "Scale", Vector3 { x: 1.0, y: 1.0, z: 1.0 })?;
                }
            }
        }
        ui.ease(&self.heart, "Opacity", if open { 1.0 } else { 0.0 }, if open { 260 } else { 120 })
    }
}
