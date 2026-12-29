//! One piece as it is drawn in the grid. It moves as a whole, so that nothing is drawn
//! again when it only goes elsewhere.

use super::{Known, PAD};
use crate::motion::{Layer, Rgb, Ui, CALM};
use crate::panel::piece::{face, Face, Piece};
use crate::panel::quick::Board;
use crate::parts::{over, Area, More, Round, Track, Words};
use windows::core::Result;
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::ContainerVisual;

/// Room above and below the grid, for what swells there.
pub const AIR: f32 = 8.0;
/// Wide enough for words beside the sign.
const WORDY: f32 = 140.0;
/// The part with the arrow.
const ARROW: f32 = 34.0;
/// A slider starts so far from the side.
const IN: f32 = 6.0;
pub const ROUNDING: f32 = 15.0;
/// What takes one off, or changes its width, while the grid is changed.
pub const MARK: f32 = 22.0;
/// So far the button to take one off reaches over its corner.
const OUT: f32 = 6.0;

pub enum Body {
    Button(Round),
    Slide { pane: Round, track: Track, more: Option<Round> },
}

pub struct Cell {
    pub piece: Piece,
    /// In the grid.
    pub at: Area,
    pub root: ContainerVisual,
    pub body: Body,
    list: bool,
    mark: Option<Layer>,
}

/// Where the button with the arrow is on a slider of this size.
fn arrow((w, h): (f32, f32)) -> Area {
    (w - 38.0, h / 2.0 - 15.0, 30.0, 30.0)
}

fn body(ui: &Ui, piece: &Piece, size: (f32, f32), list: bool, hues: [Rgb; 2]) -> Result<Body> {
    let all = (0.0, 0.0, size.0, size.1);
    if piece.slides() {
        // Without room for both, the slider is what counts.
        let list = list && size.0 > 200.0;
        let more = if list { Some(Round::new(ui, ('\u{e76c}', 11.0), arrow(size))?.bare()?) } else { None };
        let wide = size.0 - IN * 2.0 - if list { ARROW - IN } else { 0.0 };
        return Ok(Body::Slide { pane: Round::shaped(ui, (' ', 10.0), all, ROUNDING, More::Nothing)?, track: Track::new(ui, (IN, 0.0, wide, size.1))?, more });
    }
    let more = if list && size.0 >= WORDY { More::Split(size.0 - ARROW) } else { More::Nothing };
    Ok(Body::Button(Round::shaped(ui, (' ', if size.0 >= WORDY { 18.0 } else { 17.0 }), all, ROUNDING, more)?.hued(hues)))
}

fn words(f: Face, wide: f32) -> Words {
    if wide >= WORDY { Words::Beside(f.title, f.state, f.part) } else { Words::Under(f.short) }
}

impl Cell {
    pub fn new(ui: &Ui, piece: Piece, at: Area, list: bool, hues: [Rgb; 2]) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        let body = body(ui, &piece, (at.2, at.3), list, hues)?;
        let me = Self { piece, at, root, body, list, mark: None };
        me.fill(ui)?;
        me.root.SetOffset(ui.v3(me.place()))?;
        Ok(me)
    }

    /// Puts what it has into it.
    fn fill(&self, ui: &Ui) -> Result<()> {
        let all = self.root.Children()?;
        all.RemoveAll()?;
        match &self.body {
            Body::Button(r) => all.InsertAtTop(&r.root)?,
            Body::Slide { pane, track, more } => {
                all.InsertAtTop(&pane.root)?;
                all.InsertAtTop(&track.root)?;
                more.iter().try_for_each(|m| all.InsertAtTop(&m.root))?;
            }
        }
        if let Some(m) = &self.mark {
            all.InsertAtTop(&m.visual)?;
        }
        self.root.SetSize(ui.v2((self.at.2, self.at.3)))?;
        self.root.SetCenterPoint(ui.v3((self.at.2 / 2.0, self.at.3 / 2.0)))
    }

    /// Where it rests, in DIPs of what scrolls.
    fn place(&self) -> (f32, f32) {
        (super::AROUND + PAD + self.at.0, AIR + self.at.1)
    }

    /// Takes on a place, and glides there unless it is `held`.
    pub fn fit(&mut self, ui: &Ui, at: Area, list: bool, hues: [Rgb; 2], held: bool) -> Result<bool> {
        let was = std::mem::replace(&mut self.at, at);
        let new = (was.2 - at.2).abs() > 0.01 || (was.3 - at.3).abs() > 0.01 || self.list != list;
        if new {
            self.list = list;
            self.body = body(ui, &self.piece, (at.2, at.3), list, hues)?;
            self.mark = None;
            self.fill(ui)?;
        }
        if !held && (was.0, was.1) != (at.0, at.1) {
            self.go(ui)?;
        }
        Ok(new)
    }

    /// Back to where it belongs.
    pub fn go(&self, ui: &Ui) -> Result<()> {
        let to = ui.v3(self.place());
        ui.glide(&self.root, "Offset.X", to.x)?;
        ui.glide(&self.root, "Offset.Y", to.y)
    }

    /// Follows the pointer, with its corner at a place in what scrolls.
    pub fn follow(&self, ui: &Ui, at: (f32, f32)) -> Result<()> {
        let to = ui.v3(at);
        ui.ease(&self.root, "Offset.X", to.x, 1)?;
        ui.ease(&self.root, "Offset.Y", to.y, 1)
    }

    pub fn rise(&self, ui: &Ui) -> Result<()> {
        self.root.SetScale(Vector3 { x: 0.8, y: 0.8, z: 1.0 })?;
        self.root.SetOpacity(0.0)?;
        ui.rise(&self.root, 0)
    }

    pub fn leave(&self, ui: &Ui) -> Result<()> {
        ui.ease(&self.root, "Opacity", 0.0, 120)?;
        ui.zoom(&self.root, 0.8, CALM)
    }

    /// As things are now. A slider that is held shows where the finger is already.
    pub fn dress(&mut self, ui: &Ui, k: &Known, ink: Rgb, time: u64, held: bool) -> Result<()> {
        let f = face(k, &self.piece);
        match &mut self.body {
            Body::Button(r) => {
                let on = f.on;
                r.sign(f.sign);
                r.work(f.busy);
                r.say(words(f, self.at.2));
                r.dress(ui, ink, on)
            }
            Body::Slide { pane, track, more } => {
                pane.dress(ui, ink, false)?;
                if let Some(m) = more {
                    m.dress(ui, ink, false)?;
                }
                if held {
                    return Ok(());
                }
                let hue = k.hues()[(ink.0 <= 0.5) as usize];
                if self.piece == Piece::Screen {
                    return track.go(ui, ink, hue, '\u{e706}', k.shine(), false, time);
                }
                let (level, muted) = k.sound.unwrap_or_default();
                track.go(ui, ink, hue, Board::sound_sign(level, muted), level, muted, time)
            }
        }
    }

    /// Shows how it can be changed, or not any more.
    pub fn marked(&mut self, ui: &Ui, ink: Option<Rgb>) -> Result<()> {
        if let Some(old) = self.mark.take() {
            self.root.Children()?.Remove(&old.visual)?;
        }
        let Some(ink) = ink else { return Ok(()) };
        let size = (self.at.2 + OUT, self.at.3 + OUT);
        let mark = ui.layer(size, |c| {
            let (full, other) = (c.color(ink, 0.92)?, c.color(over(ink), 1.0)?);
            c.disc((9.0, 9.0), 8.5, &full);
            c.pill((5.0, 8.1, 8.0, 1.8), &other);
            // Along the corner that can be pulled.
            let (x, y, r) = (size.0 - ROUNDING, size.1 - ROUNDING, ROUNDING - 4.5);
            let at = |part: f32| {
                let (sin, cos) = (part * std::f32::consts::FRAC_PI_2).sin_cos();
                (x + r * cos, y + r * sin)
            };
            (1..8).try_for_each(|i| c.line(at(i as f32 / 9.0), at((i + 1) as f32 / 9.0), 2.4, &full))
        })?;
        mark.visual.SetOffset(ui.v3((-OUT, -OUT)))?;
        mark.fade(ui, true, 160)?;
        self.root.Children()?.InsertAtTop(&mark.visual)?;
        self.mark = Some(mark);
        Ok(())
    }

    /// The button on it with the part that is meant: all but the arrow, or only that.
    pub fn button(&mut self, more: bool) -> Option<(&mut Round, (f32, f32))> {
        let wide = self.at.2;
        let split = self.list && wide >= WORDY;
        match &mut self.body {
            Body::Button(_) if more && !split => None,
            Body::Button(r) => Some((r, if more { (wide - ARROW, ARROW) } else { (0.0, if split { wide - ARROW } else { wide }) })),
            Body::Slide { more: Some(m), .. } if more => Some((m, (0.0, 30.0))),
            Body::Slide { .. } => None,
        }
    }

    /// Where its arrow is on it, if it has one.
    pub fn arrow(&self) -> Option<Area> {
        match &self.body {
            Body::Button(_) => (self.list && self.at.2 >= WORDY).then_some((self.at.2 - ARROW, 0.0, ARROW, self.at.3)),
            Body::Slide { more, .. } => more.as_ref().map(|m| m.at),
        }
    }

    pub fn track(&mut self) -> Option<&mut Track> {
        match &mut self.body {
            Body::Slide { track, .. } => Some(track),
            _ => None,
        }
    }
}
