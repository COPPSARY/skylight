//! The Ribbon theme's decorations: a bow that sits on a corner of the island,
//! and a faint pattern of bows, cats, hearts and paws inside it.

use crate::render::icons::{self, Icon};
use crate::theme::rgb;
use crate::ui::{Canvas, Ui};
use crate::views::parts::tinted;
use std::cell::Cell;
use windows::core::Result;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

type Point = (f32, f32);
type Ink = (f32, f32, f32);

const LINE: Ink = (0.08, 0.0, 0.02);

/// The bow: its picture, and the size of its icon in it.
const BOW: Point = (52.0, 52.0);
const BOW_SIZE: f32 = 44.0;
/// Its middle from the upper left of the island, size and tilt, open and closed.
/// A notch hangs from the top of the screen, so there it sits lower.
const OPEN: (Point, f32) = ((15.0, 11.0), 1.0);
const CLOSED: (Point, f32) = ((8.0, 6.0), 0.5);
const LOWER: f32 = 9.0;
const TILT: f32 = -30.0;

/// The pattern, more than the largest island, and how strong it is.
const SHEET: Point = (840.0, 440.0);
const FAINT: f32 = 0.16;

/// Draws the bow with its middle here, `size` being that of its 24 x 24 grid.
pub fn bow(c: &Canvas, (x, y): Point, size: f32, colour: Ink) -> Result<()> {
    let at = |px: f32, py: f32| (x + (px - 12.0) * size / 24.0, y + (py - 12.0) * size / 24.0);
    let unit = size / 24.0;
    let draw = |icon: &Icon, ink| tinted(c, icon, (x, y), size, ink, 1.0);
    draw(&icons::BOW, colour)?;
    draw(&icons::BOW_LINE, LINE)?;
    for (from, to) in [((8.8, 11.2), (5.6, 9.8)), ((8.8, 13.0), (5.8, 14.2)), ((15.2, 11.2), (18.4, 9.8)), ((15.2, 13.0), (18.2, 14.2))] {
        c.line(at(from.0, from.1), at(to.0, to.1), 0.8 * unit, &c.color(LINE, 1.0)?)?;
    }
    c.disc(at(12.0, 12.0), 3.7 * unit, &c.color(LINE, 1.0)?);
    c.disc(at(12.0, 12.0), 2.8 * unit, &c.color(colour, 1.0)?);
    c.disc(at(11.0, 11.0), 0.8 * unit, &c.color((1.0, 1.0, 1.0), 0.7)?);
    Ok(())
}

/// Bows, cats, hearts and paw prints in turn, in rows that are half a step apart,
/// over a box of this size.
pub fn pattern(c: &Canvas, (x, y, w, h): (f32, f32, f32, f32), step: f32, colour: Ink) -> Result<()> {
    let shapes = [&icons::BOW, &icons::CAT, &icons::HEART, &icons::PAW];
    let (across, down) = ((w / step) as usize, (h / step) as usize);
    for row in 0..down {
        let shift = if row % 2 == 0 { 0.25 } else { 0.75 };
        for i in 0..across {
            let at = (x + (i as f32 + shift) * step, y + (row as f32 + 0.5) * step);
            tinted(c, shapes[(i + row) % shapes.len()], at, step * 0.56, colour, FAINT)?;
        }
    }
    Ok(())
}

pub struct Ribbon {
    /// Goes over the outline, so the bow can stand out past the edge.
    pub bow: ContainerVisual,
    /// The rest stays inside the island.
    pub inside: ContainerVisual,
    /// Has to be kept at the top, in the middle.
    pub middle: ContainerVisual,
    knot: ContainerVisual,
    /// Two sets of brushes and visuals so colour changes can cross-fade.
    pictures: [[CompositionSurfaceBrush; 2]; 2],
    layers: [[SpriteVisual; 2]; 2],
    active: Cell<usize>,
    colour: Cell<[u8; 3]>,
    notch: bool,
    /// Whether the island is open, once that is known.
    open: Option<bool>,
}

/// Draws the bow and the pattern in a colour.
fn paint(ui: &Ui, [knot, sheet]: &[CompositionSurfaceBrush; 2], colour: [u8; 3]) -> Result<()> {
    let ink = rgb(colour);
    let draw = |on: &CompositionSurfaceBrush, size: Point, what: &dyn Fn(&Canvas) -> Result<()>| {
        on.SetSurface(&ui.gpu.surface(size, ui.scale, |dc| what(&Canvas { dc, text: &ui.text }))?)
    };
    draw(knot, BOW, &|c| bow(c, (BOW.0 / 2.0, BOW.1 / 2.0), BOW_SIZE, ink))?;
    draw(sheet, SHEET, &|c| pattern(c, (0.0, 0.0, SHEET.0, SHEET.1), 34.0, ink))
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

impl Ribbon {
    pub fn new(ui: &Ui, notch: bool, colour: [u8; 3]) -> Result<Self> {
        let c = &ui.c;
        let pictures = [
            [c.CreateSurfaceBrush()?, c.CreateSurfaceBrush()?],
            [c.CreateSurfaceBrush()?, c.CreateSurfaceBrush()?],
        ];
        paint(ui, &pictures[0], colour)?;
        let picture = |size: Point, brush: &CompositionSurfaceBrush, opacity: f32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetSize(ui.v2(size))?;
            v.SetBrush(brush)?;
            v.SetOpacity(opacity)?;
            Ok(v)
        };
        let part = || c.CreateContainerVisual();
        let (top, inside, middle, knot) = (part()?, part()?, part()?, part()?);
        inside.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;

        knot.SetSize(ui.v2(BOW))?;
        knot.SetCenterPoint(ui.v3((BOW.0 / 2.0, BOW.1 / 2.0)))?;
        knot.SetRotationAngleInDegrees(TILT)?;
        let bow0 = picture(BOW, &pictures[0][0], 1.0)?;
        let bow1 = picture(BOW, &pictures[1][0], 0.0)?;
        knot.Children()?.InsertAtTop(&bow0)?;
        knot.Children()?.InsertAtTop(&bow1)?;
        top.Children()?.InsertAtTop(&knot)?;

        let sheet0 = picture(SHEET, &pictures[0][1], 1.0)?;
        let sheet1 = picture(SHEET, &pictures[1][1], 0.0)?;
        for s in [&sheet0, &sheet1] {
            s.SetOffset(ui.v3((-SHEET.0 / 2.0, 0.0)))?;
            middle.Children()?.InsertAtTop(s)?;
        }
        inside.Children()?.InsertAtTop(&middle)?;
        Ok(Self {
            bow: top,
            inside,
            middle,
            knot,
            pictures,
            layers: [[bow0, sheet0], [bow1, sheet1]],
            active: Cell::new(0),
            colour: Cell::new(colour),
            notch,
            open: None,
        })
    }

    pub fn recolour(&self, ui: &Ui, to: [u8; 3], fade_ms: Option<u64>) -> Result<()> {
        if self.colour.replace(to) == to {
            return Ok(());
        }
        let fade = fade_ms.filter(|_| ui.motion);
        let old = self.active.get();
        if let Some(time) = fade {
            let next = 1 - old;
            paint(ui, &self.pictures[next], to)?;
            self.active.set(next);
            for v in &self.layers[next] {
                fade_visual(ui, v, 0.0, None)?;
                fade_visual(ui, v, 1.0, Some(time))?;
            }
            for v in &self.layers[old] {
                fade_visual(ui, v, 0.0, Some(time))?;
            }
        } else {
            paint(ui, &self.pictures[old], to)?;
            for v in &self.layers[old] {
                fade_visual(ui, v, 1.0, None)?;
            }
            for v in &self.layers[1 - old] {
                fade_visual(ui, v, 0.0, None)?;
            }
        }
        Ok(())
    }

    /// The bow grows when the island opens.
    pub fn fit(&mut self, ui: &Ui, open: bool) -> Result<()> {
        if self.open == Some(open) {
            return Ok(());
        }
        let first = self.open.replace(open).is_none();
        let ((x, y), size) = if open { OPEN } else { CLOSED };
        let y = if self.notch { y + LOWER } else { y };
        let at = ui.v3((x - BOW.0 / 2.0, y - BOW.1 / 2.0));
        let zoom = Vector3 { x: size, y: size, z: 1.0 };
        if first || !ui.motion {
            self.knot.SetOffset(at)?;
            self.knot.SetScale(zoom)?;
        } else {
            ui.spring_v3(&self.knot, "Offset", at)?;
            ui.spring_v3(&self.knot, "Scale", zoom)?;
        }
        Ok(())
    }
}
