//! The status items on their own small pane, at the right end of the screen.

use crate::glass::Glass;
use crate::layout::text;
use crate::motion::{color, Layer, Rgb, Ui, CALM};
use crate::render::Canvas;
use crate::render::text::{style, Align, Style};
use crate::status::Status;
use crate::stretch::Form;
use windows::core::Result;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

pub const TALL: f32 = 40.0;
const ROUND: f32 = 14.0;
/// Around it runs what is left of a focus timer, this wide and so far inside.
const RING: (f32, f32) = (2.0, 1.5);
const GREEN: Rgb = (0.19, 0.82, 0.35);
const PAD: f32 = 7.0;
const SIGN: f32 = 16.0;
const SMALL: Style = style(11.5, 600.0, Align::Center);
const CLOCK: Style = style(13.0, 620.0, Align::Right);
const DATE: Style = style(11.0, 480.0, Align::Right);
const ORANGE: Rgb = (1.0, 0.62, 0.04);

/// A part that can be clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The icons that the taskbar hides.
    Hidden,
    Mic,
    Language,
    Quick,
    Clock,
}

/// Each part with where it starts and how wide it is, in DIPs.
pub type Parts = Vec<(Part, f32, f32)>;

fn signs(s: &Status) -> Vec<char> {
    let mut all = vec![s.net_sign(), s.sound_sign()];
    all.extend(s.battery_sign());
    all
}

/// How full the battery is, which a large dock also says in words.
fn charge(s: &Status, form: Form) -> Option<String> {
    s.battery.filter(|_| form == Form::Large).map(|b| format!("{}%", b.0))
}

/// Where everything goes, and how wide it is together. `pad` is air at both ends.
pub fn plan(ui: &Ui, s: &Status, pad: f32, form: Form) -> Result<(Parts, f32)> {
    let slim = form == Form::Slim;
    let date = if slim { 0.0 } else { ui.text.width(&s.date, DATE)? };
    let clock = ui.text.width(&s.time, CLOCK)?.max(date).ceil() + 2.0;
    let mut all = vec![];
    if !slim {
        all.push((Part::Hidden, SIGN - 2.0));
    }
    if s.mic {
        all.push((Part::Mic, SIGN));
    }
    if !slim {
        all.push((Part::Language, ui.text.width(&s.language, SMALL)?.ceil() + 2.0));
    }
    let words = charge(s, form).map(|t| ui.text.width(&t, SMALL)).transpose()?.map_or(0.0, |w| w.ceil() + 8.0);
    all.push((Part::Quick, signs(s).len() as f32 * (SIGN + 7.0) - 7.0 + words));
    all.push((Part::Clock, clock));
    let mut x = PAD + pad;
    let parts = all.into_iter().map(|(part, wide)| {
        x += wide + 14.0;
        (part, x - wide - 14.0, wide + 14.0)
    }).collect();
    Ok((parts, x + PAD + pad))
}

/// Draws the parts, here and at the lower end of the control center.
pub fn paint(ui: &Ui, c: &Canvas, s: &Status, parts: &Parts, ink: Rgb, form: Form) -> Result<()> {
    let (full, soft) = (c.color(ink, 0.95)?, c.color(ink, 0.66)?);
    for (part, x, wide) in parts {
        let (x, wide) = (x + 7.0, wide - 14.0);
        match part {
            Part::Hidden => ui.text.sign(c.dc, '\u{e70e}', 11.0, (x, 0.0, SIGN - 2.0, TALL), &soft)?,
            Part::Mic => ui.text.sign(c.dc, '\u{e720}', SIGN, (x, 0.0, SIGN, TALL), &c.color(ORANGE, 1.0)?)?,
            // On a layer of its own, as it fades when it changes.
            Part::Language => {}
            Part::Quick => {
                for (i, sign) in signs(s).into_iter().enumerate() {
                    ui.text.sign(c.dc, sign, SIGN, (x + i as f32 * (SIGN + 7.0), 0.0, SIGN, TALL), &full)?;
                }
                if let Some(text) = charge(s, form) {
                    let from = signs(s).len() as f32 * (SIGN + 7.0) - 1.0;
                    ui.text.draw(c.dc, &text, SMALL, (x + from, 0.0, wide - from, TALL), &full)?;
                }
            }
            Part::Clock if form == Form::Slim => ui.text.draw(c.dc, &s.time, CLOCK, (x, 0.0, wide, TALL), &full)?,
            Part::Clock => {
                ui.text.draw(c.dc, &s.time, CLOCK, (x, 4.0, wide, 17.0), &full)?;
                ui.text.draw(c.dc, &s.date, DATE, (x, 20.0, wide, 16.0), &soft)?;
            }
        }
    }
    Ok(())
}

/// What is typed, which turns into another one.
pub struct Word {
    layer: Layer,
    said: Option<(String, bool, f32)>,
}

impl Word {
    /// On the layer with the other status items.
    pub fn new(ui: &Ui, on: &Layer) -> Result<Self> {
        let layer = ui.blank((10.0, TALL))?;
        layer.fade(ui, true, 1)?;
        on.visual.Children()?.InsertAtTop(&layer.visual)?;
        Ok(Self { layer, said: None })
    }

    pub fn show(&mut self, ui: &Ui, s: &Status, parts: &Parts, ink: Rgb) -> Result<()> {
        let at = parts.iter().find(|p| p.0 == Part::Language);
        self.layer.visual.SetIsVisible(at.is_some())?;
        let Some((_, x, wide)) = at else { return Ok(()) };
        self.layer.visual.SetOffset(ui.v3((x + 7.0, 0.0)))?;
        let size = (wide - 14.0, TALL);
        let new = Some((s.language.clone(), ink.0 > 0.5, size.0));
        if self.said == new {
            return Ok(());
        }
        let other = self.said.as_ref().is_some_and(|o| o.0 != s.language);
        self.said = new;
        let draw = |c: &Canvas| ui.text.draw(c.dc, &s.language, SMALL, (0.0, 0.0, size.0, TALL), &c.color(ink, 0.95)?);
        if other { self.layer.melt(ui, size, draw) } else { self.layer.redraw(ui, size, draw) }
    }
}

pub struct Capsule {
    pub glass: Glass,
    layer: Layer,
    word: Word,
    lit: SpriteVisual,
    parts: Parts,
    pub wide: f32,
    /// Air at its ends, for corners that need it.
    pub pad: f32,
    pub form: Form,
    /// Its left end, `X` in pixels.
    from: CompositionPropertySet,
    drawn: Option<(Status, bool, f32, Form)>,
    over: Option<Part>,
    ring: Option<(ShapeVisual, CompositionRoundedRectangleGeometry, CompositionColorBrush)>,
}

impl Capsule {
    /// `size` is the set with the size of the icons, which it goes by.
    pub fn new(ui: &Ui, size: &CompositionPropertySet) -> Result<Self> {
        let glass = Glass::new(ui, ROUND, 100.0)?;
        let layer = ui.blank((10.0, TALL))?;
        let lit = ui.c.CreateSpriteVisual()?;
        lit.SetOpacity(0.0)?;
        let round = ui.c.CreateRoundedRectangleGeometry()?;
        round.SetCornerRadius(ui.v2((ROUND - 4.0, ROUND - 4.0)))?;
        let e = ui.c.CreateExpressionAnimationWithExpression(&"v.Size".into())?;
        e.SetReferenceParameter(&"v".into(), &lit)?;
        round.StartAnimation(&"Size".into(), &e)?;
        lit.SetClip(&ui.c.CreateGeometricClipWithGeometry(&round)?)?;
        glass.front.Children()?.InsertAtTop(&lit)?;
        glass.front.Children()?.InsertAtTop(&layer.visual)?;
        layer.show(ui, true)?;
        let word = Word::new(ui, &layer)?;
        let from = ui.set(&[("X", 0.0)])?;
        let (high, middle) = (text::side_high(ui.scale), text::side_middle(ui.scale));
        let sets = [("z", size), ("f", &from)];
        glass.keep()?;
        ui.follow(&glass.at, "Y", &format!("Round({middle} - {high} / 2)"), &sets)?;
        ui.follow(&glass.at, "H", &high, &sets)?;
        ui.follow(&layer.visual, "Offset", &format!("Vector3(f.X, Round({middle} - {}), 0)", ui.px(TALL / 2.0)), &sets)?;
        Ok(Self { form: Form::Normal, from, glass, layer, word, lit, parts: vec![], wide: 0.0, pad: 0.0, drawn: None, over: None, ring: None })
    }

    /// Draws what is new. True if it is wider or narrower than before.
    pub fn show(&mut self, ui: &Ui, s: &Status) -> Result<bool> {
        let new = Some((s.clone(), self.glass.dark, self.pad, self.form));
        if self.drawn == new {
            return Ok(false);
        }
        let form = self.form;
        let other = self.drawn.replace((s.clone(), self.glass.dark, self.pad, form)).is_some_and(|d| d.3 != form);
        let was = self.wide;
        (self.parts, self.wide) = plan(ui, s, self.pad, form)?;
        let ink = if self.glass.dark { (1.0, 1.0, 1.0) } else { (0.05, 0.05, 0.07) };
        let parts = &self.parts;
        self.layer.redraw(ui, (self.wide, TALL), |c| paint(ui, c, s, parts, ink, form))?;
        self.word.show(ui, s, parts, ink)?;
        if other {
            // Not all of it was there before, so it comes instead of jumping there.
            self.layer.visual.SetOpacity(0.0)?;
            self.layer.fade(ui, true, 200)?;
            self.over = None;
            ui.ease(&self.lit, "Opacity", 0.0, 80)?;
        }
        Ok(was != self.wide)
    }

    /// Shows how much is left of a focus timer, from 0 to 1, or that there is none.
    pub fn ring(&mut self, ui: &Ui, left: Option<f32>, resting: bool) -> Result<()> {
        let Some(left) = left else {
            // Nothing of it is kept for those who do not use one.
            return self.ring.take().map_or(Ok(()), |r| self.glass.front.Children()?.Remove(&r.0));
        };
        if self.ring.is_none() {
            let g = ui.c.CreateRoundedRectangleGeometry()?;
            let sets = [("b", &self.glass.at)];
            let inset = ui.px(RING.1 + RING.0 / 2.0);
            ui.follow(&g, "Offset", &format!("Vector2(b.X + {inset}, b.Y + {inset})"), &sets)?;
            ui.follow(&g, "Size", &format!("Vector2(Max(b.W - {0}, 0), Max(b.H - {0}, 0))", inset * 2.0), &sets)?;
            let round = format!("Max(Min(b.H / 2, b.Round) - {inset}, 0) * b.Soft");
            ui.follow(&g, "CornerRadius", &format!("Vector2({round}, {round})"), &sets)?;
            let (shape, brush) = (ui.c.CreateSpriteShapeWithGeometry(&g)?, ui.c.CreateColorBrush()?);
            shape.SetStrokeThickness(ui.px(RING.0))?;
            shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeBrush(&brush)?;
            let v = ui.c.CreateShapeVisual()?;
            v.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            v.Shapes()?.Append(&shape)?;
            self.glass.front.Children()?.InsertAtTop(&v)?;
            g.SetTrimEnd(left)?;
            self.ring = Some((v, g, brush));
        }
        let Some((_, g, brush)) = &self.ring else { return Ok(()) };
        brush.SetColor(color(if resting { GREEN } else { ORANGE }, 0.95))?;
        ui.ease(g, "TrimEnd", left.clamp(0.0, 1.0), 300)
    }

    /// Ends at `right` in pixels. How high it is follows from the size of the dock.
    pub fn place(&self, ui: &Ui, right: f32, moving: bool) -> Result<()> {
        let wide = ui.px(self.wide).round();
        self.from.InsertScalar(&"X".into(), right - wide)?;
        for (name, v) in [("X", right - wide), ("W", wide)] {
            if moving { ui.spring(&self.glass.at, name, v, CALM)? } else { self.glass.at.InsertScalar(&name.into(), v)? }
        }
        Ok(())
    }

    /// The middle of a part, in DIPs from its left end.
    pub fn middle(&self, part: Part) -> f32 {
        self.parts.iter().find(|p| p.0 == part).map_or(self.wide / 2.0, |p| p.1 + p.2 / 2.0)
    }

    /// The part at `x` DIPs from its left end. The ends belong to the first and
    /// the last, so the corner of the screen is the clock.
    pub fn hit(&self, x: f32) -> Option<Part> {
        self.parts.iter().rfind(|p| x >= p.1).or(self.parts.first()).map(|p| p.0)
    }

    /// Lights up the part that is under the pointer.
    pub fn hover(&mut self, ui: &Ui, part: Option<Part>, (x, y): (f32, f32), high: f32) -> Result<()> {
        if self.over == part {
            return Ok(());
        }
        let from_none = self.over.is_none();
        self.over = part;
        let Some((_, at, wide)) = self.parts.iter().find(|p| Some(p.0) == part) else {
            return ui.ease(&self.lit, "Opacity", 0.0, 160);
        };
        let ink = if self.glass.dark { (1.0, 1.0, 1.0) } else { (0.0, 0.0, 0.0) };
        self.lit.SetBrush(&ui.c.CreateColorBrushWithColor(color(ink, 1.0))?)?;
        let size = Vector2 { x: ui.px(*wide), y: high - ui.px(8.0) };
        let to = x + ui.px(*at);
        self.lit.SetOffset(Vector3 { x: if from_none { to } else { self.lit.Offset()?.x }, y: y + ui.px(4.0), z: 0.0 })?;
        self.lit.SetSize(size)?;
        ui.glide(&self.lit, "Offset.X", to)?;
        ui.ease(&self.lit, "Opacity", 0.13, 100)
    }
}
