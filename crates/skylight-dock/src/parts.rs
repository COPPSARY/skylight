//! What can be pressed or picked on glass, the same in every panel. The compositor
//! moves all of it, so nothing is drawn while it moves.

use crate::motion::{color, Layer, Rgb, Ui, LIVELY};
use crate::render::text::{style, Align, Style};
use crate::render::Canvas;
use windows::core::Result;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

pub type Area = (f32, f32, f32, f32);

/// Light along an edge, which comes from above on the left.
const GLINT: [(f32, f32); 3] = [(0.0, 0.34), (0.5, 0.08), (1.0, 0.22)];

struct Rim(Vec<(CompositionColorGradientStop, f32)>, CompositionLinearGradientBrush);

impl Rim {
    fn new(ui: &Ui) -> Result<Self> {
        let brush = ui.c.CreateLinearGradientBrush()?;
        brush.SetEndPoint(Vector2 { x: 1.0, y: 1.0 })?;
        let mut all = vec![];
        for (at, a) in GLINT {
            let stop = ui.c.CreateColorGradientStopWithOffsetAndColor(at, color((1.0, 1.0, 1.0), a))?;
            brush.ColorStops()?.Append(&stop)?;
            all.push((stop, a));
        }
        Ok(Self(all, brush))
    }

    fn ink(&self, ink: Rgb) -> Result<()> {
        // A dark line on a bright pane needs less to be seen.
        let part = if ink.0 > 0.5 { 1.0 } else { 0.45 };
        self.0.iter().try_for_each(|(stop, a)| stop.SetColor(color(ink, a * part)))
    }
}

/// How far something follows a pull: less and less, and never past `most`.
fn follow(by: f32, most: f32) -> f32 {
    most * (by / most * 0.55).tanh()
}

/// How a pull shapes something of this size: where it goes, and how much longer one
/// way and thinner the other it gets.
fn shape((x, y): (f32, f32), (w, h): (f32, f32)) -> ((f32, f32), (f32, f32)) {
    let (x, y) = (follow(x, 15.0), follow(y, 15.0));
    let size = |along: f32, across: f32, side: f32| 1.0 + (4.0 + along.abs() * 0.36 - across.abs() * 0.13) / side;
    ((x * 0.42, y * 0.42), (size(x, y, w), size(y, x, h)))
}

/// Something that rests at `at`, in DIPs, swells while it is pressed and gives way
/// while it is pulled `by` so much.
pub fn squeeze(ui: &Ui, what: &ContainerVisual, at: (f32, f32), size: (f32, f32), by: (f32, f32)) -> Result<()> {
    let ((x, y), (wide, tall)) = shape(by, size);
    let place = ui.v3((at.0 + x, at.1 + y));
    for (name, v) in [("Offset.X", place.x), ("Offset.Y", place.y), ("Scale.X", wide), ("Scale.Y", tall)] {
        ui.spring(what, name, v, LIVELY)?;
    }
    Ok(())
}

/// It goes back to how it was.
pub fn relax(ui: &Ui, what: &ContainerVisual, at: (f32, f32)) -> Result<()> {
    let place = ui.v3(at);
    for (name, v) in [("Offset.X", place.x), ("Offset.Y", place.y), ("Scale.X", 1.0), ("Scale.Y", 1.0)] {
        ui.spring(what, name, v, LIVELY)?;
    }
    Ok(())
}

/// The same as a short press, for the keyboard.
pub fn tap(ui: &Ui, what: &ContainerVisual, size: (f32, f32)) -> Result<()> {
    use crate::motion::Way::*;
    for (name, side) in [("Scale.X", size.0), ("Scale.Y", size.1)] {
        let more = 4.4 / side;
        let steps = [(0.0, 1.0, Out), (0.28, 1.0 + more, Out), (0.66, 1.0 - more * 0.12, Both), (1.0, 1.0, Both)];
        ui.play(what, name, &steps, 340, 1)?;
    }
    Ok(())
}

/// What else is on a button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum More {
    Nothing,
    /// An arrow in a part of its own, which starts here.
    Split(f32),
}

/// What is written on a button.
#[derive(Clone, Debug, PartialEq)]
pub enum Words {
    /// Its name in the middle, without a sign.
    Name(String),
    /// Below its sign.
    Under(String),
    /// Beside its sign: what it is, how it is, and how far something is.
    Beside(String, String, Option<f32>),
}

const NAME: Style = style(13.0, 580.0, Align::Center);
const UNDER: Style = style(11.5, 540.0, Align::Center);
const TITLE: Style = style(13.0, 620.0, Align::Left);
const STATE: Style = style(11.5, 500.0, Align::Left);

/// A ring that turns while something goes on. It is only made for that time.
pub struct Ring(pub ShapeVisual);

impl Ring {
    /// Around a place in DIPs.
    pub fn new(ui: &Ui, ink: Rgb, (x, y): (f32, f32)) -> Result<Self> {
        const SIDE: f32 = 20.0;
        let c = &ui.c;
        let root = c.CreateShapeVisual()?;
        root.SetSize(ui.v2((SIDE, SIDE)))?;
        root.SetOffset(ui.v3((x - SIDE / 2.0, y - SIDE / 2.0)))?;
        root.SetCenterPoint(Vector3 { x: ui.px(SIDE) / 2.0, y: ui.px(SIDE) / 2.0, z: 0.0 })?;
        for (part, a) in [(1.0, 0.22), (0.3, 0.95)] {
            let g = c.CreateEllipseGeometry()?;
            g.SetCenter(Vector2 { x: ui.px(SIDE) / 2.0, y: ui.px(SIDE) / 2.0 })?;
            g.SetRadius(Vector2 { x: ui.px(7.0), y: ui.px(7.0) })?;
            g.SetTrimEnd(part)?;
            let line = c.CreateSpriteShapeWithGeometry(&g)?;
            line.SetStrokeThickness(ui.px(2.0))?;
            line.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            line.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            line.SetStrokeBrush(&c.CreateColorBrushWithColor(color(ink, a))?)?;
            root.Shapes()?.Append(&line)?;
        }
        root.SetOpacity(0.0)?;
        ui.ease(&root, "Opacity", 1.0, 200)?;
        ui.spin(&root)?;
        Ok(Self(root))
    }
}

/// Without its numbers, as one that only counts should not fade each time.
fn letters(sign: char, words: &Option<Words>) -> String {
    let text = match words {
        None => String::new(),
        Some(Words::Name(t) | Words::Under(t)) => t.clone(),
        Some(Words::Beside(a, b, _)) => format!("{a}\n{b}"),
    };
    text.chars().filter(|c| !c.is_ascii_digit()).chain([sign]).collect()
}

/// A button with fully round or only rounded ends. It swells and lights up where it
/// is pressed, and gives way when it is pulled.
pub struct Round {
    pub root: ContainerVisual,
    face: CompositionColorBrush,
    cover: SpriteVisual,
    /// On the part below the pointer.
    wash: SpriteVisual,
    full: SpriteVisual,
    white: CompositionColorBrush,
    light: SpriteVisual,
    shine: Vec<(CompositionColorGradientStop, f32)>,
    rim: Rim,
    lines: ShapeVisual,
    /// Its sign, and the same for when it is on.
    signs: [Layer; 2],
    sign: (char, f32),
    more: More,
    words: Option<Words>,
    /// Its colour when it is on, over dark and over bright glass. Otherwise that of
    /// the words around it.
    hue: Option<[Rgb; 2]>,
    /// In DIPs.
    pub at: Area,
    /// How far the light below a finger reaches, across.
    far: f32,
    drawn: Option<(bool, bool)>,
    /// Which of the signs are drawn as they should look now. The other waits until it
    /// is needed, which it mostly never is.
    ready: [bool; 2],
    over: Option<(f32, f32)>,
    /// Turns in the place of its sign while what it switches is on its way.
    works: bool,
    ring: Option<Ring>,
    /// Whether it was on, and what it said.
    said: Option<(bool, String)>,
}

impl Round {
    pub fn new(ui: &Ui, sign: (char, f32), at: Area) -> Result<Self> {
        Self::shaped(ui, sign, at, at.3 / 2.0, More::Nothing)
    }

    pub fn shaped(ui: &Ui, sign: (char, f32), at: Area, round: f32, more: More) -> Result<Self> {
        let c = &ui.c;
        let size = ui.v2((at.2, at.3));
        let root = c.CreateContainerVisual()?;
        root.SetSize(size)?;
        root.SetOffset(ui.v3((at.0, at.1)))?;
        root.SetCenterPoint(Vector3 { x: size.x / 2.0, y: size.y / 2.0, z: 0.0 })?;
        let round = (ui.px(round)).min(size.y / 2.0).min(size.x / 2.0);
        // Its line is half a pixel wide on each side, so this must not be rounded.
        let shape = |inset: f32| -> Result<CompositionRoundedRectangleGeometry> {
            let g = c.CreateRoundedRectangleGeometry()?;
            g.SetOffset(Vector2 { x: inset, y: inset })?;
            g.SetSize(Vector2 { x: size.x - inset * 2.0, y: size.y - inset * 2.0 })?;
            g.SetCornerRadius(Vector2 { x: round - inset, y: round - inset })?;
            Ok(g)
        };
        let inside = c.CreateContainerVisual()?;
        inside.SetSize(size)?;
        inside.SetClip(&c.CreateGeometricClipWithGeometry(&shape(0.0)?)?)?;
        root.Children()?.InsertAtTop(&inside)?;
        let fill = |brush: &CompositionColorBrush, a: f32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetSize(size)?;
            v.SetBrush(brush)?;
            v.SetOpacity(a)?;
            inside.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let (face, white) = (c.CreateColorBrush()?, c.CreateColorBrush()?);
        let (cover, full, wash) = (fill(&face, 0.10)?, fill(&white, 0.0)?, fill(&face, 0.0)?);
        // The light under the finger.
        let spot = c.CreateRadialGradientBrush()?;
        let mut shine = vec![];
        for (at, a) in [(0.0, 0.5), (0.45, 0.24), (1.0, 0.0)] {
            let stop = c.CreateColorGradientStopWithOffsetAndColor(at, color((1.0, 1.0, 1.0), a))?;
            spot.ColorStops()?.Append(&stop)?;
            shine.push((stop, a));
        }
        let far = at.2.max(at.3 * 2.0);
        let light = c.CreateSpriteVisual()?;
        light.SetSize(ui.v2((far, far)))?;
        light.SetBrush(&spot)?;
        light.SetOpacity(0.0)?;
        inside.Children()?.InsertAtTop(&light)?;
        let rim = Rim::new(ui)?;
        let line = c.CreateSpriteShapeWithGeometry(&shape(ui.px(0.5))?)?;
        line.SetStrokeThickness(ui.px(1.0))?;
        line.SetStrokeBrush(&rim.1)?;
        let lines = c.CreateShapeVisual()?;
        lines.SetSize(size)?;
        lines.Shapes()?.Append(&line)?;
        root.Children()?.InsertAtTop(&lines)?;
        let layer = || ui.blank((at.2, at.3));
        let signs = [layer()?, layer()?];
        for s in &signs {
            root.Children()?.InsertAtTop(&s.visual)?;
        }
        Ok(Self { root, face, cover, wash, full, white, light, shine, rim, lines, signs, sign, more, words: None, hue: None, at, far, drawn: None, ready: [false; 2], over: None, works: false, ring: None, said: None })
    }

    pub fn hued(mut self, hue: [Rgb; 2]) -> Self {
        self.hue = Some(hue);
        self
    }

    /// Only its sign is seen, until the pointer is on it.
    pub fn bare(self) -> Result<Self> {
        self.cover.SetOpacity(0.0)?;
        self.lines.SetOpacity(0.0)?;
        Ok(self)
    }

    /// Shows another sign from now on.
    pub fn sign(&mut self, sign: char) {
        if std::mem::replace(&mut self.sign.0, sign) != sign {
            self.drawn = None;
        }
    }

    /// Whether something goes on that it has to show.
    pub fn work(&mut self, on: bool) {
        if std::mem::replace(&mut self.works, on) != on {
            self.drawn = None;
        }
    }

    /// The middle of its sign.
    fn middle(&self) -> (f32, f32) {
        let (w, h) = (self.at.2, self.at.3);
        match (&self.words, self.more) {
            (Some(Words::Beside(..)), _) => (FROM / 2.0, h / 2.0),
            (Some(Words::Under(_)), _) => (w / 2.0, h / 2.0 - 10.0),
            (_, More::Split(at)) => (at / 2.0, h / 2.0),
            _ => (w / 2.0, h / 2.0),
        }
    }

    /// Has these words on it from now on.
    pub fn say(&mut self, words: Words) {
        if self.words.as_ref() != Some(&words) {
            self.words = Some(words);
            self.drawn = None;
        }
    }

    /// How it looks now: with what colour, and whether it is on.
    pub fn dress(&mut self, ui: &Ui, ink: Rgb, on: bool) -> Result<()> {
        let bright = ink.0 > 0.5;
        let was = self.drawn.replace((bright, on));
        if was == self.drawn {
            return Ok(());
        }
        let hue = self.hue.map_or(ink, |h| h[!bright as usize]);
        if was.map(|w| w.0) != Some(bright) {
            self.ready = [false; 2];
            self.face.SetColor(color(ink, 1.0))?;
            self.white.SetColor(color(hue, 1.0))?;
            self.rim.ink(ink)?;
            for (stop, a) in &self.shine {
                stop.SetColor(color(if bright { ink } else { (1.0, 1.0, 1.0) }, *a))?;
            }
        }
        if !std::mem::replace(&mut self.ready[on as usize], true) {
            let size = (self.at.2, self.at.3);
            let (sign, more, words) = ((if self.works { ' ' } else { self.sign.0 }, self.sign.1), self.more, &self.words);
            let ink = if on { over(hue) } else { ink };
            let draw = |c: &Canvas| match words {
                Some(w) => write(ui, c, ink, size, sign, more, w),
                None => paint(ui, c, ink, size, sign, more),
            };
            let says = Some((on, letters(sign.0, words)));
            // One that is switched fades as a whole already.
            let melts = self.said.as_ref().is_some_and(|s| s.0 == on) && self.said != says;
            let layer = &mut self.signs[on as usize];
            if melts { layer.melt(ui, size, draw)? } else { layer.redraw(ui, size, draw)? }
            self.said = says;
            if let Some(old) = self.ring.take() {
                self.root.Children()?.Remove(&old.0)?;
            }
            if self.works {
                let ring = Ring::new(ui, ink, self.middle())?;
                self.root.Children()?.InsertAtTop(&ring.0)?;
                self.ring = Some(ring);
            }
        }
        ui.ease(&self.full, "Opacity", if !on { 0.0 } else if self.hue.is_some() { 1.0 } else { 0.92 }, 160)?;
        self.signs[0].fade(ui, !on, 160)?;
        self.signs[1].fade(ui, on, 160)
    }

    pub fn holds(&self, (x, y): (f32, f32), more: f32) -> bool {
        let (w, h) = (self.at.2 / 2.0, self.at.3 / 2.0);
        let (x, y) = ((x - self.at.0 - w).abs(), (y - self.at.1 - h).abs());
        if w == h { x.hypot(y) <= w + more } else { x <= w + more && y <= h + more }
    }

    pub fn hover(&mut self, ui: &Ui, on: bool) -> Result<()> {
        self.hover_part(ui, on.then_some((0.0, self.at.2)))
    }

    /// Lights up only from somewhere on, and so far.
    pub fn hover_part(&mut self, ui: &Ui, part: Option<(f32, f32)>) -> Result<()> {
        if std::mem::replace(&mut self.over, part) == part {
            return Ok(());
        }
        if let Some((x, w)) = part {
            self.wash.SetOffset(ui.v3((x, 0.0)))?;
            self.wash.SetSize(ui.v2((w, self.at.3)))?;
        }
        ui.ease(&self.wash, "Opacity", if part.is_some() { 0.10 } else { 0.0 }, if part.is_some() { 120 } else { 200 })
    }

    /// Pressed, or pulled while pressed: where it began, and where the pointer is.
    pub fn press(&self, ui: &Ui, from: (f32, f32), to: (f32, f32)) -> Result<()> {
        squeeze(ui, &self.root, (self.at.0, self.at.1), (self.at.2, self.at.3), (to.0 - from.0, to.1 - from.1))?;
        self.light.SetOffset(ui.v3((to.0 - self.at.0 - self.far / 2.0, to.1 - self.at.1 - self.far / 2.0)))?;
        ui.ease(&self.light, "Opacity", 1.0, 100)
    }

    pub fn release(&self, ui: &Ui) -> Result<()> {
        relax(ui, &self.root, (self.at.0, self.at.1))?;
        ui.ease(&self.light, "Opacity", 0.0, 480)
    }

    /// The same as a short press, for the keyboard.
    pub fn tap(&self, ui: &Ui) -> Result<()> {
        tap(ui, &self.root, (self.at.2, self.at.3))
    }
}

fn paint(ui: &Ui, c: &Canvas, ink: Rgb, (w, h): (f32, f32), (sign, size): (char, f32), more: More) -> Result<()> {
    let full = c.color(ink, 0.95)?;
    let arrow = |x: f32, w: f32| ui.text.sign(c.dc, '\u{e76c}', 10.0, (x, 0.0, w, h), &full);
    match more {
        More::Nothing => ui.text.sign(c.dc, sign, size, (0.0, 0.0, w, h), &full),
        More::Split(at) => {
            c.card((at, 0.0, ui.scale.floor().max(1.0) / ui.scale, h), 0.0, &c.color(ink, 0.16)?);
            ui.text.sign(c.dc, sign, size, (0.0, 0.0, at, h), &full)?;
            arrow(at, w - at)
        }
    }
}

/// Where the words begin that are beside a sign.
const FROM: f32 = 42.0;

/// The same with words. An arrow has a part of its own at the right end.
fn write(ui: &Ui, c: &Canvas, ink: Rgb, (w, h): (f32, f32), (sign, size): (char, f32), more: More, words: &Words) -> Result<()> {
    let (full, soft) = (c.color(ink, 0.95)?, c.color(ink, 0.72)?);
    match words {
        Words::Name(t) => ui.text.draw(c.dc, t, NAME, (6.0, 0.0, w - 12.0, h), &full),
        Words::Under(t) => {
            ui.text.sign(c.dc, sign, size, (0.0, h / 2.0 - 23.0, w, 26.0), &full)?;
            ui.text.draw(c.dc, t, UNDER, (4.0, h / 2.0 + 6.0, w - 8.0, 18.0), &full)
        }
        Words::Beside(title, state, part) => {
            let end = if let More::Split(at) = more { at } else { w - 4.0 };
            if end < w - 4.0 {
                c.card((end, 0.0, ui.scale.floor().max(1.0) / ui.scale, h), 0.0, &c.color(ink, 0.16)?);
                ui.text.sign(c.dc, '\u{e76c}', 10.0, (end, 0.0, w - end, h), &full)?;
            }
            ui.text.sign(c.dc, sign, size, (0.0, 0.0, FROM, h), &full)?;
            let wide = end - FROM - 6.0;
            let up = if part.is_some() { 4.0 } else { 0.0 };
            if state.is_empty() {
                ui.text.draw(c.dc, title, TITLE, (FROM, -up, wide, h), &full)?;
            } else {
                ui.text.draw(c.dc, title, TITLE, (FROM, h / 2.0 - 18.0 - up, wide, 18.0), &full)?;
                ui.text.draw(c.dc, state, STATE, (FROM, h / 2.0 - up, wide, 17.0), &soft)?;
            }
            if let Some(part) = part {
                let y = h / 2.0 + 17.0;
                c.pill((FROM, y, wide, 3.0), &c.color(ink, 0.22)?);
                c.pill((FROM, y, (wide * part.clamp(0.0, 1.0)).max(3.0), 3.0), &full);
            }
            Ok(())
        }
    }
}

/// Black or white, whichever can be read on a colour.
pub fn over((r, g, b): Rgb) -> Rgb {
    if 0.213 * r + 0.715 * g + 0.072 * b > 0.55 { (0.0, 0.0, 0.0) } else { (1.0, 1.0, 1.0) }
}

/// How long each end of the thumb takes to swing, in milliseconds. The end in front
/// is quicker, so that it stretches on its way like a drop.
const AHEAD: u64 = 50;
const BEHIND: u64 = 84;

/// The piece of glass on what is picked. It glides from one to the next.
pub struct Thumb {
    pub root: ShapeVisual,
    /// Its sides `L`, `T`, `R` and `B` in pixels.
    at: CompositionPropertySet,
    fill: CompositionColorBrush,
    rim: Rim,
    lines: Vec<(CompositionRoundedRectangleGeometry, f32)>,
    now: Option<Area>,
}

impl Thumb {
    /// `round` is in DIPs.
    pub fn new(ui: &Ui, round: f32) -> Result<Self> {
        let c = &ui.c;
        let root = c.CreateShapeVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        root.SetOpacity(0.0)?;
        let at = ui.set(&[("L", 0.0), ("T", 0.0), ("R", 0.0), ("B", 0.0)])?;
        let (fill, rim) = (c.CreateColorBrush()?, Rim::new(ui)?);
        let mut lines = vec![];
        for line in [false, true] {
            // The line is all inside.
            let inset = if line { ui.px(0.5) } else { 0.0 };
            let g = c.CreateRoundedRectangleGeometry()?;
            ui.follow(&g, "Offset", &format!("Vector2(a.L + {inset}, a.T + {inset})"), &[("a", &at)])?;
            let size = format!("Vector2(Max(a.R - a.L - {0}, 0), Max(a.B - a.T - {0}, 0))", inset * 2.0);
            ui.follow(&g, "Size", &size, &[("a", &at)])?;
            let shape = c.CreateSpriteShapeWithGeometry(&g)?;
            if line {
                shape.SetStrokeThickness(ui.px(1.0))?;
                shape.SetStrokeBrush(&rim.1)?;
            } else {
                shape.SetFillBrush(&fill)?;
            }
            root.Shapes()?.Append(&shape)?;
            lines.push((g, inset));
        }
        let me = Self { root, at, fill, rim, lines, now: None };
        me.round(ui, round)?;
        Ok(me)
    }

    /// How round its corners are, in DIPs.
    pub fn round(&self, ui: &Ui, round: f32) -> Result<()> {
        let round = ui.px(round);
        self.lines.iter().try_for_each(|(g, inset)| g.SetCornerRadius(Vector2 { x: round - inset, y: round - inset }))
    }

    pub fn ink(&self, ink: Rgb) -> Result<()> {
        self.fill.SetColor(color(ink, 0.13))?;
        self.rim.ink(ink)
    }

    /// Goes to a place in pixels, or away. Without `moving` it is there at once.
    pub fn go(&mut self, ui: &Ui, to: Option<Area>, moving: bool) -> Result<()> {
        if self.now == to {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.now, to);
        let Some(new) = to else { return ui.ease(&self.root, "Opacity", 0.0, 120) };
        for (what, v, swing) in ends(was.filter(|_| moving), new) {
            match swing {
                Some(time) => ui.swing(&self.at, what, v, time)?,
                // Only another animation surely ends one that still swings.
                None => ui.ease(&self.at, what, v, 1)?,
            }
        }
        ui.ease(&self.root, "Opacity", 1.0, 90)
    }
}

/// Where each side goes, and how long it swings. None for at once.
fn ends(was: Option<Area>, (x, y, w, h): Area) -> [(&'static str, f32, Option<u64>); 4] {
    let (right, down) = was.map_or((true, true), |o| (x + w / 2.0 >= o.0 + o.2 / 2.0, y + h / 2.0 >= o.1 + o.3 / 2.0));
    let swing = |ahead: bool| was.map(|_| if ahead { AHEAD } else { BEHIND });
    [("L", x, swing(!right)), ("T", y, swing(!down)), ("R", x + w, swing(right)), ("B", y + h, swing(down))]
}

/// A slider that is as large as its line in a list, with its name on it.
pub struct Slider {
    pub root: ContainerVisual,
    words: Layer,
    full: SpriteVisual,
    brush: CompositionColorBrush,
    /// In DIPs.
    pub at: Area,
    pub level: f32,
    drawn: Option<(bool, char, String, i32)>,
}

const WORDS: Style = style(13.0, 540.0, Align::Left);
const COUNT: Style = style(12.5, 540.0, Align::Right);

impl Slider {
    pub fn new(ui: &Ui, at: Area, round: f32) -> Result<Self> {
        let c = &ui.c;
        let size = (at.2, at.3);
        let root = c.CreateContainerVisual()?;
        root.SetSize(ui.v2(size))?;
        root.SetOffset(ui.v3((at.0, at.1)))?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetSize(ui.v2(size))?;
        shape.SetCornerRadius(ui.v2((round, round)))?;
        root.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        let brush = c.CreateColorBrush()?;
        let fill = |a: f32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetSize(ui.v2(size))?;
            v.SetBrush(&brush)?;
            v.SetOpacity(a)?;
            root.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let (_, full) = (fill(0.07)?, fill(0.17)?);
        full.SetSize(Vector2 { x: 0.0, y: ui.px(at.3).round() })?;
        let words = ui.blank(size)?;
        words.fade(ui, true, 1)?;
        root.Children()?.InsertAtTop(&words.visual)?;
        Ok(Self { root, words, full, brush, at, level: 0.0, drawn: None })
    }

    /// The value for a place, which is the part of the way from its left end.
    pub fn value(&self, x: f32) -> f32 {
        ((x - self.at.0) / self.at.2).clamp(0.0, 1.0)
    }

    pub fn go(&mut self, ui: &Ui, ink: Rgb, sign: char, name: &str, level: f32, time: u64) -> Result<()> {
        self.level = level.clamp(0.0, 1.0);
        ui.ease(&self.full, "Size.X", ui.px(self.at.2 * self.level).round(), time)?;
        let new = Some((ink.0 > 0.5, sign, name.to_string(), (self.level * 100.0).round() as i32));
        if self.drawn == new {
            return Ok(());
        }
        self.drawn = new;
        self.brush.SetColor(color(ink, 1.0))?;
        let (w, h) = (self.at.2, self.at.3);
        let text = format!("{}%", (self.level * 100.0).round());
        self.words.redraw(ui, (w, h), |c| {
            let full = c.color(ink, 0.95)?;
            ui.text.sign(c.dc, sign, 15.0, (8.0, 0.0, 22.0, h), &full)?;
            ui.text.draw(c.dc, name, WORDS, (38.0, 0.0, w - 96.0, h), &full)?;
            ui.text.draw(c.dc, &text, COUNT, (w - 58.0, 0.0, 46.0, h), &full)
        })
    }
}

/// Side of the knob of a track, and how thick the track is.
const KNOB: f32 = 20.0;
const THIN: f32 = 4.0;
/// Room for its sign at the left, and for the number at the right.
pub const SIGN: f32 = 38.0;
const NUMBER: f32 = 44.0;

/// A slim line with a knob, its sign before it and its number after it.
pub struct Track {
    pub root: ContainerVisual,
    under: CompositionColorBrush,
    done: SpriteVisual,
    hue: CompositionColorBrush,
    knob: SpriteVisual,
    sign: Layer,
    count: Layer,
    /// The whole row, in DIPs.
    pub at: Area,
    pub level: f32,
    /// Room for the number, which a short one has not.
    number: f32,
    drawn: Option<(bool, bool, char, i32)>,
}

impl Track {
    pub fn new(ui: &Ui, at: Area) -> Result<Self> {
        let c = &ui.c;
        let number = if at.2 < 200.0 { 8.0 } else { NUMBER };
        let root = c.CreateContainerVisual()?;
        root.SetSize(ui.v2((at.2, at.3)))?;
        root.SetOffset(ui.v3((at.0, at.1)))?;
        let (under, hue) = (c.CreateColorBrush()?, c.CreateColorBrush()?);
        let top = (at.3 - THIN) / 2.0;
        let line = |brush: &CompositionColorBrush, wide: f32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetOffset(ui.v3((SIGN, top)))?;
            v.SetSize(ui.v2((wide, THIN)))?;
            v.SetBrush(brush)?;
            root.Children()?.InsertAtTop(&v)?;
            // Round ends, however long it is.
            let g = c.CreateRoundedRectangleGeometry()?;
            let e = c.CreateExpressionAnimationWithExpression(&"v.Size".into())?;
            e.SetReferenceParameter(&"v".into(), &v)?;
            g.StartAnimation(&"Size".into(), &e)?;
            g.SetCornerRadius(ui.v2((THIN / 2.0, THIN / 2.0)))?;
            v.SetClip(&c.CreateGeometricClipWithGeometry(&g)?)?;
            Ok(v)
        };
        line(&under, at.2 - SIGN - number)?;
        let done = line(&hue, 0.0)?;
        let knob = c.CreateSpriteVisual()?;
        let side = KNOB + 4.0;
        knob.SetSize(ui.v2((side, side)))?;
        knob.SetCenterPoint(ui.v3((side / 2.0, side / 2.0)))?;
        knob.SetOffset(ui.v3((SIGN - 2.0, (at.3 - side) / 2.0)))?;
        // As fine as it is when it swells.
        let picture = ui.gpu.surface((side, side), ui.scale * 1.5, |dc| {
            let c = Canvas { dc };
            let middle = side / 2.0;
            for (more, a) in [(1.6, 0.06), (1.0, 0.10), (0.5, 0.18)] {
                c.disc((middle, middle + 0.3), KNOB / 2.0 + more, &c.color((0.0, 0.0, 0.0), a)?);
            }
            c.disc((middle, middle), KNOB / 2.0, &c.color((1.0, 1.0, 1.0), 1.0)?);
            Ok(())
        })?;
        let brush = c.CreateSurfaceBrushWithSurface(&picture)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        knob.SetBrush(&brush)?;
        root.Children()?.InsertAtTop(&knob)?;
        let layer = |x: f32, w: f32| -> Result<Layer> {
            let l = ui.blank((w, at.3))?;
            l.visual.SetOffset(ui.v3((x, 0.0)))?;
            l.fade(ui, true, 1)?;
            root.Children()?.InsertAtTop(&l.visual)?;
            Ok(l)
        };
        let (sign, count) = (layer(0.0, 28.0)?, layer(at.2 - NUMBER, NUMBER)?);
        Ok(Self { root, under, done, hue, knob, sign, count, at, level: 0.0, number, drawn: None })
    }

    /// Where the middle of the knob can go, from the left end of the row.
    fn way(&self) -> (f32, f32) {
        (SIGN + KNOB / 2.0, self.at.2 - self.number - KNOB / 2.0)
    }

    pub fn value(&self, x: f32) -> f32 {
        let (from, to) = self.way();
        ((x - self.at.0 - from) / (to - from)).clamp(0.0, 1.0)
    }

    /// `off` greys it, such as sound that is muted.
    pub fn go(&mut self, ui: &Ui, ink: Rgb, hue: Rgb, sign: char, level: f32, off: bool, time: u64) -> Result<()> {
        self.level = level.clamp(0.0, 1.0);
        let (from, to) = self.way();
        let middle = from + (to - from) * self.level;
        ui.ease(&self.done, "Size.X", ui.px(middle - SIGN).round(), time)?;
        ui.ease(&self.knob, "Offset.X", ui.px(middle - KNOB / 2.0 - 2.0).round(), time)?;
        let bright = ink.0 > 0.5;
        let new = (bright, off, sign, (self.level * 100.0).round() as i32);
        let was = self.drawn.replace(new);
        if was == Some(new) {
            return Ok(());
        }
        if was.map(|w| (w.0, w.1)) != Some((bright, off)) {
            self.under.SetColor(color(ink, 0.2))?;
            self.hue.SetColor(if off { color(ink, 0.34) } else { color(hue, 1.0) })?;
        }
        if was.map(|w| (w.0, w.2)) != Some((bright, sign)) {
            self.sign.redraw(ui, (28.0, self.at.3), |c| ui.text.sign(c.dc, sign, 17.0, (0.0, 0.0, 28.0, self.at.3), &c.color(ink, 0.95)?))?;
        }
        if self.number < NUMBER {
            return Ok(());
        }
        let text = format!("{}%", new.3);
        self.count.redraw(ui, (NUMBER, self.at.3), |c| {
            ui.text.draw(c.dc, &text, COUNT, (0.0, 0.0, NUMBER, self.at.3), &c.color(ink, if off { 0.5 } else { 0.95 })?)
        })
    }

    /// The knob swells while it is held.
    pub fn hold(&self, ui: &Ui, on: bool) -> Result<()> {
        ui.zoom(&self.knob, if on { 1.22 } else { 1.0 }, LIVELY)
    }
}

/// In the pixels of a window whose pane starts at `around`.
pub fn pixels(ui: &Ui, around: f32, (x, y, w, h): Area) -> Area {
    whole(ui.scale, (around + x, around + y, w, h))
}

/// A box in whole pixels. Its sides are rounded and not its size, so that boxes that
/// touch still do.
pub fn whole(scale: f32, (x, y, w, h): Area) -> Area {
    let at = |v: f32| (v * scale).round();
    (at(x), at(y), at(x + w) - at(x), at(y + h) - at(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_are_on_whole_pixels_and_still_touch() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let (a, b) = (whole(scale, (34.0, 34.0, 167.0, 78.0)), whole(scale, (201.0, 34.0, 167.0, 78.0)));
            assert!([a.0, a.1, a.2, a.3, b.0].iter().all(|v| v.fract() == 0.0));
            assert_eq!(a.0 + a.2, b.0);
        }
    }

    #[test]
    fn a_pull_gives_way_less_and_less() {
        let far = |by| shape((by, 0.0), (34.0, 34.0)).0 .0;
        assert_eq!(far(0.0), 0.0);
        assert!(far(10.0) > 1.5 && far(20.0) - far(10.0) < far(10.0) && far(4000.0) < 7.0);
        assert_eq!(far(-10.0), -far(10.0));
        let (_, (wide, tall)) = shape((30.0, 0.0), (34.0, 34.0));
        assert!(wide > tall && tall > 1.0, "longer the way it is pulled: {wide} {tall}");
        let (wide, tall) = shape((0.0, 0.0), (167.0, 78.0)).1;
        assert!(((wide - 1.0) * 167.0 - 4.0).abs() < 0.01 && ((tall - 1.0) * 78.0 - 4.0).abs() < 0.01, "a large one swells as much");
    }

    #[test]
    fn only_other_words_fade() {
        let says = |title: &str, state: &str| letters('a', &Some(Words::Beside(title.into(), state.into(), None)));
        assert_eq!(says("24:59", "Focus"), says("24:58", "Focus"));
        assert_ne!(says("Wi-Fi", "Connecting"), says("Wi-Fi", "Home"));
        assert_ne!(letters('a', &None), letters('b', &None));
    }

    #[test]
    fn the_end_in_front_is_ahead() {
        let (a, b) = ((6.0, 100.0, 600.0, 42.0), (6.0, 142.0, 600.0, 42.0));
        let time = |all: [(&str, f32, Option<u64>); 4], what| all.iter().find(|e| e.0 == what).unwrap().2;
        let down = ends(Some(a), b);
        assert!(time(down, "B") < time(down, "T"));
        let up = ends(Some(b), a);
        assert!(time(up, "T") < time(up, "B"));
        assert!(ends(None, a).iter().all(|e| e.2.is_none()), "there at once");
        assert_eq!(ends(None, a).map(|e| e.1), [6.0, 100.0, 606.0, 142.0]);
    }
}
