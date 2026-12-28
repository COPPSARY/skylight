//! Small animated parts shared by views.

use crate::render::icons::{self, Icon};
use crate::render::text::{style, Align, Style};
use crate::sources::levels::BANDS;
use crate::sources::media::Art;
use crate::sources::plugins::Logo;
use crate::ui::{ms, Canvas, Kept, Ui};
use windows::core::Result;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Color;
use windows::UI::Composition::*;

pub fn color((r, g, b): (f32, f32, f32), a: f32) -> Color {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
    Color { A: byte(a), R: byte(r), G: byte(g), B: byte(b) }
}

/// The logo of a plugin on a dark tile, as many are white and see-through.
pub fn logo(ui: &Ui, c: &Canvas, logo: &Logo, at: (f32, f32), size: f32) -> Result<()> {
    let round = size * 0.23;
    c.card((at.0 - size / 2.0, at.1 - size / 2.0, size, size), round, &c.color((0.12, 0.12, 0.14), 1.0)?);
    ui.gpu.rounded(c.dc, &logo.0, logo.1, at, size, round)
}

pub fn icon(c: &Canvas, icon: &Icon, at: (f32, f32), size: f32, alpha: f32) -> Result<()> {
    let ink = c.white(alpha)?;
    icons::draw(c.dc, icons::themed(icon), (at.0 - size / 2.0, at.1 - size / 2.0, size), &ink)
}

pub fn tinted(
    c: &Canvas, icon: &Icon, at: (f32, f32), size: f32, tint: (f32, f32, f32), alpha: f32,
) -> Result<()> {
    let ink = c.color(tint, alpha)?;
    icons::draw(c.dc, icons::themed(icon), (at.0 - size / 2.0, at.1 - size / 2.0, size), &ink)
}

/// The colour of the marks and titles in a theme that has its own.
pub fn theme_tint() -> Option<(f32, f32, f32)> {
    let (r, g, b) = crate::theme::line();
    if crate::theme::angel() {
        // Its outline is pale, so this is a shade deeper.
        Some((r * 0.7, g * 0.7, b * 0.8))
    } else {
        crate::theme::cute().then(|| crate::theme::accent((r, g, b)))
    }
}

/// How the name of a card is written. Bolder in a theme with marks of its own.
pub fn title_style() -> Style {
    if theme_tint().is_some() { style(16.5, 800.0, Align::Left) } else { style(14.0, 650.0, Align::Left) }
}

/// What a card is called, at its top.
pub fn title(c: &Canvas, text: &str, area: (f32, f32, f32, f32)) -> Result<()> {
    let ink = match theme_tint() {
        Some(tint) => c.color(tint, 1.0)?,
        None => c.white(0.95)?,
    };
    c.text.draw(c.dc, text, title_style(), area, &ink)
}

/// The same, made smaller should it not fit.
pub fn title_fit(c: &Canvas, text: &str, area: (f32, f32, f32, f32)) -> Result<()> {
    let ink = match theme_tint() {
        Some(tint) => c.color(tint, 1.0)?,
        None => c.white(0.95)?,
    };
    c.text.draw(c.dc, text, c.text.fit(text, title_style(), area.2)?, area, &ink)
}

/// A button of a card. The one that is meant most is solid.
pub fn button(c: &Canvas, text: &str, area: (f32, f32, f32, f32), first: bool, alpha: f32) -> Result<()> {
    c.pill(area, &c.white(if first { 0.95 } else { 0.14 } * alpha)?);
    let ink = if first { c.color(crate::theme::inverse(), 1.0)? } else { c.white(alpha)? };
    c.text.draw(c.dc, text, style(14.5, 620.0, Align::Center), area, &ink)
}

/// Rounded bar with a fill the compositor can move on its own.
pub struct Slider {
    pub root: ContainerVisual,
    track: SpriteVisual,
    fill: SpriteVisual,
    outline: CompositionRoundedRectangleGeometry,
    size: (f32, f32),
    /// How full it was last said to be.
    part: std::cell::Cell<f32>,
    _ink: [Kept; 2],
}

impl Slider {
    pub fn new(ui: &Ui, size: (f32, f32)) -> Result<Self> {
        let sprite = |alpha| -> Result<(SpriteVisual, Kept)> {
            let v = ui.c.CreateSpriteVisual()?;
            v.SetSize(ui.v2(size))?;
            let (brush, ink) = ui.ink_brush(alpha)?;
            v.SetBrush(&brush)?;
            Ok((v, ink))
        };
        let ((track, under), (fill, over)) = (sprite(0.22)?, sprite(0.92)?);
        let outline = ui.c.CreateRoundedRectangleGeometry()?;
        outline.SetSize(ui.v2(size))?;
        outline.SetCornerRadius(ui.v2((size.1 / 2.0, size.1 / 2.0)))?;
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2(size))?;
        root.SetCenterPoint(ui.v3((size.0 / 2.0, size.1 / 2.0)))?;
        root.SetClip(&ui.c.CreateGeometricClipWithGeometry(&outline)?)?;
        root.Children()?.InsertAtTop(&track)?;
        root.Children()?.InsertAtTop(&fill)?;
        Ok(Self { root, track, fill, outline, size, part: Default::default(), _ink: [under, over] })
    }

    /// Makes it `long`, as full as it was.
    pub fn resize(&mut self, ui: &Ui, long: f32) -> Result<()> {
        self.size.0 = long;
        for v in [&self.track, &self.fill] {
            v.SetSize(ui.v2(self.size))?;
        }
        self.outline.SetSize(ui.v2(self.size))?;
        self.root.SetSize(ui.v2(self.size))?;
        self.root.SetCenterPoint(ui.v3((long / 2.0, self.size.1 / 2.0)))?;
        self.set(ui, self.part.get())
    }

    /// Gets thicker while it is held.
    pub fn hold(&self, ui: &Ui, on: bool) -> Result<()> {
        let (long, thick) = if on { (1.015, 1.8) } else { (1.0, 1.0) };
        ui.spring_v3(&self.root, "Scale", Vector3 { x: long, y: thick, z: 1.0 })
    }

    pub fn set(&self, ui: &Ui, part: f32) -> Result<()> {
        self.part.set(part);
        self.fill.StopAnimation(&"Size.X".into())?;
        self.fill.SetSize(ui.v2((self.size.0 * part.clamp(0.0, 1.0), self.size.1)))
    }

    /// Fills up steadily over `seconds` without any work from this process.
    pub fn run(&self, ui: &Ui, from: f32, seconds: f64) -> Result<()> {
        self.set(ui, from)?;
        let a = ui.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(
            1.0, self.size.0 * ui.scale, &ui.c.CreateLinearEasingFunction()?,
        )?;
        a.SetDuration(ms((seconds.clamp(0.01, 80_000.0) * 1000.0) as u64))?;
        self.fill.StartAnimation(&"Size.X".into(), &a)
    }
}

/// Artwork that keeps its rounded corners while it moves and grows.
pub struct Cover {
    pub visual: SpriteVisual,
    outline: CompositionRoundedRectangleGeometry,
    brush: CompositionSurfaceBrush,
}

impl Cover {
    pub fn new(ui: &Ui) -> Result<Self> {
        let brush = ui.c.CreateSurfaceBrush()?;
        brush.SetStretch(CompositionStretch::UniformToFill)?;
        let outline = ui.c.CreateRoundedRectangleGeometry()?;
        let visual = ui.c.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        visual.SetClip(&ui.c.CreateGeometricClipWithGeometry(&outline)?)?;
        visual.SetOpacity(0.0)?;
        Ok(Self { visual, outline, brush })
    }

    pub fn paint(&self, ui: &Ui, art: Option<&Art>) -> Result<()> {
        let surface = match art {
            Some(art) => ui.gpu.image(&art.pixels, art.side)?,
            None => ui.gpu.surface((60.0, 60.0), ui.scale, |dc| {
                let c = Canvas { dc, text: &ui.text };
                c.fill((0.17, 0.17, 0.18));
                icon(&c, &icons::NOTE, (30.0, 30.0), 32.0, 0.6)
            })?,
        };
        self.brush.SetSurface(&surface)
    }

    pub fn arrange(&self, ui: &Ui, at: (f32, f32), side: f32, radius: f32) -> Result<()> {
        ui.spring_v3(&self.visual, "Offset", ui.v3(at))?;
        ui.spring_v2(&self.visual, "Size", ui.v2((side, side)))?;
        ui.spring_v2(&self.outline, "Size", ui.v2((side, side)))?;
        ui.spring_v2(&self.outline, "CornerRadius", ui.v2((radius, radius)))
    }
}

/// Live waveform.
pub struct Bars {
    pub root: ShapeVisual,
    bars: Vec<CompositionRoundedRectangleGeometry>,
    brush: CompositionColorBrush,
    /// Heights they have, or are on the way to.
    heights: std::cell::Cell<[f32; BANDS]>,
}

pub const BARS: (f32, f32) = (22.0, 20.0);
const BAR: f32 = 2.4;

impl Bars {
    pub fn new(ui: &Ui) -> Result<Self> {
        let root = ui.c.CreateShapeVisual()?;
        root.SetSize(ui.v2(BARS))?;
        root.SetOpacity(0.0)?;
        let brush = ui.c.CreateColorBrushWithColor(color(crate::theme::ink(), 1.0))?;
        let step = (BARS.0 - BAR) / (BANDS - 1) as f32;
        let mut bars = vec![];
        for i in 0..BANDS {
            let bar = ui.c.CreateRoundedRectangleGeometry()?;
            bar.SetSize(ui.v2((BAR, BAR)))?;
            bar.SetCornerRadius(ui.v2((BAR / 2.0, BAR / 2.0)))?;
            let center = ui.c.CreateExpressionAnimationWithExpression(
                &"Vector2(x, (h - this.Target.Size.Y) / 2)".into(),
            )?;
            center.SetScalarParameter(&"x".into(), i as f32 * step * ui.scale)?;
            center.SetScalarParameter(&"h".into(), BARS.1 * ui.scale)?;
            bar.StartAnimation(&"Offset".into(), &center)?;
            let shape = ui.c.CreateSpriteShapeWithGeometry(&bar)?;
            shape.SetFillBrush(&brush)?;
            root.Shapes()?.Append(&shape)?;
            bars.push(bar);
        }
        Ok(Self { root, bars, brush, heights: Default::default() })
    }

    pub fn tint(&self, ui: &Ui, to: (f32, f32, f32)) -> Result<()> {
        let a = ui.c.CreateColorKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, color(to, 1.0))?;
        a.SetDuration(ms(400))?;
        self.brush.StartAnimation(&"Color".into(), &a)
    }

    pub fn set(&self, ui: &Ui, levels: &[f32; BANDS]) -> Result<()> {
        let mut heights = self.heights.get();
        for (i, (bar, level)) in self.bars.iter().zip(levels).enumerate() {
            let height = BAR + (BARS.1 - BAR) * level;
            // Too little to be seen.
            if ((height - heights[i]) * ui.scale).abs() < 0.3 {
                continue;
            }
            heights[i] = height;
            let to = Vector2 { x: BAR * ui.scale, y: height * ui.scale };
            let a = ui.c.CreateVector2KeyFrameAnimation()?;
            a.InsertKeyFrame(1.0, to)?;
            a.SetDuration(ms(60))?;
            bar.StartAnimation(&"Size".into(), &a)?;
        }
        self.heights.set(heights);
        Ok(())
    }
}
