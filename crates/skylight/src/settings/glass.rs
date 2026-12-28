//! The pane of glass that the settings lie on, from clear to black. Its colours
//! come from Skylight Control.

use super::*;
use crate::shape::{apple_glass, GLINT};
use crate::sources::behind::Shot;
use crate::views::parts::color;
use windows::core::Interface;
use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::*;
#[cfg(windows)]
use crate::lens;
#[cfg(not(windows))]
use crate::render::blur;

/// How round the window is, and how much what is behind it is blurred, in DIPs.
pub(super) const ROUND: f32 = 42.0;
const BLUR: f32 = 15.0;
const VIVID: f32 = 1.55;

/// What is done to the picture of what is behind it.
#[cfg(windows)]
pub fn haze(scale: f32) -> lens::Haze {
    lens::Haze { blur: BLUR * scale, rim: 4.0 * scale, vivid: VIVID, dim: 0.0 }
}
/// Nearly black, with a little blue.
const TINT: Rgb = (0.022, 0.022, 0.030);

fn mix(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}

/// How much of the colour covers what is behind. `black` is what the user set and
/// `light` how bright it is there, both from 0 to 1. White text has to stay easy
/// to read in front of a white window.
fn cover(black: f32, light: f32) -> f32 {
    (mix(0.42, 1.0, black.powf(0.95)) + 0.16 * light * (1.0 - black)).min(1.0)
}

/// The least that covers Apple's glass. It darkens what is behind by itself,
/// though not enough for white text in front of a white window.
const APPLE: f32 = 0.45;

/// The same on Linux, where nothing blurs what is behind the window.
const PLAIN: f32 = 0.78;

/// How bright a picture is, as the eye sees it.
fn light(pixels: &[u8]) -> f32 {
    let all = pixels.as_chunks::<4>().0;
    let sum: f32 = all.iter().map(|p| p[0] as f32 * 0.072 + p[1] as f32 * 0.715 + p[2] as f32 * 0.213).sum();
    sum / 255.0 / all.len().max(1) as f32
}

pub(super) struct Glass {
    pub root: ContainerVisual,
    pane: SpriteVisual,
    image: CompositionSurfaceBrush,
    tint: CompositionColorBrush,
    #[cfg(windows)]
    rim: (SpriteVisual, CompositionNineGridBrush, CompositionSurfaceBrush),
    /// What the edge is drawn from.
    #[cfg(windows)]
    edge: Option<lens::Pane>,
    /// The plain edge, for when there is nothing to bend.
    #[cfg(windows)]
    line: ShapeVisual,
    /// How bright it was behind the last time.
    light: f32,
    black: f32,
}

impl Glass {
    pub fn new(ui: &Ui, size: (f32, f32), black: f32) -> Result<Self> {
        let c = &ui.c;
        let all = Vector2 { x: 1.0, y: 1.0 };
        let root = c.CreateContainerVisual()?;
        root.SetSize(ui.v2(size))?;
        let outline = |by: f32| -> Result<CompositionRoundedRectangleGeometry> {
            let shape = c.CreateRoundedRectangleGeometry()?;
            shape.SetSize(ui.v2((size.0 - by * 2.0, size.1 - by * 2.0)))?;
            shape.SetCornerRadius(ui.v2((ROUND - by, ROUND - by)))?;
            Ok(shape)
        };
        let clipped = c.CreateContainerVisual()?;
        clipped.SetRelativeSizeAdjustment(all)?;
        let round = outline(0.0)?;
        clipped.SetClip(&c.CreateGeometricClipWithGeometry(&round)?)?;
        root.Children()?.InsertAtTop(&clipped)?;

        let sheet = |brush: &CompositionBrush| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetRelativeSizeAdjustment(all)?;
            v.SetBrush(brush)?;
            clipped.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let image = c.CreateSurfaceBrush()?;
        image.SetStretch(CompositionStretch::Fill)?;
        #[cfg(windows)]
        let pane = sheet(&image.cast()?)?;
        #[cfg(not(windows))]
        let pane = {
            let haze = blur::brush(&blur::backdrop(c)?, &image)?;
            haze.Properties()?.InsertScalar(&blur::AMOUNT.into(), BLUR * ui.scale)?;
            haze.Properties()?.InsertScalar(&blur::COLOUR.into(), VIVID)?;
            sheet(&haze.cast()?)?
        };
        #[cfg(windows)]
        let rim = {
            let (brush, image) = (c.CreateNineGridBrush()?, c.CreateSurfaceBrush()?);
            image.SetStretch(CompositionStretch::Fill)?;
            brush.SetSource(&image)?;
            brush.SetIsCenterHollow(true)?;
            (brush, image)
        };
        let tint = c.CreateColorBrush()?;
        sheet(&tint.cast()?)?;
        // It has the colour of the glass in it already.
        #[cfg(windows)]
        let rim = (sheet(&rim.0.cast()?)?, rim.0, rim.1);

        // Light on the edge, from above on the left.
        let line = c.CreateLinearGradientBrush()?;
        line.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
        line.SetEndPoint(all)?;
        for (at, part) in GLINT {
            line.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, color((1.0, 1.0, 1.0), 0.10 + part * 0.45))?)?;
        }
        let shape = c.CreateSpriteShapeWithGeometry(&outline(0.5)?)?;
        shape.SetStrokeBrush(&line)?;
        shape.SetStrokeThickness(ui.scale)?;
        let edge = c.CreateShapeVisual()?;
        edge.SetSize(ui.v2(size))?;
        edge.SetOffset(ui.v3((0.5, 0.5)))?;
        edge.Shapes()?.Append(&shape)?;
        // Apple's glass lights its own edge.
        if !apple_glass() {
            root.Children()?.InsertAtTop(&edge)?;
        }

        let me = Self {
            root, pane, image, tint,
            #[cfg(windows)]
            rim,
            #[cfg(windows)]
            edge: None,
            #[cfg(windows)]
            line: edge,
            light: 1.0, black,
        };
        me.see_through(false)?;
        Ok(me)
    }

    /// Without anything to show behind it, it is dark.
    fn see_through(&self, on: bool) -> Result<()> {
        // What is behind shows through the window itself.
        if cfg!(target_os = "linux") {
            self.pane.SetOpacity(0.0)?;
            return self.tint.SetColor(color(TINT, mix(PLAIN, 1.0, self.black)));
        }
        self.pane.SetOpacity(if on { 1.0 } else { 0.0 })?;
        #[cfg(windows)]
        {
            self.rim.0.SetOpacity(if on { 1.0 - self.black } else { 0.0 })?;
            self.line.SetOpacity(if on { self.black } else { 1.0 })?;
        }
        let cover = match (on, apple_glass()) {
            (false, _) => 1.0,
            (true, true) => mix(APPLE, 1.0, self.black),
            (true, false) => cover(self.black, self.light),
        };
        self.tint.SetColor(color(TINT, cover))
    }

    /// Draws the edge from what is behind it.
    #[cfg(windows)]
    fn polish(&mut self, ui: &Ui, real: (u32, u32)) -> Result<()> {
        let Some(pane) = &self.edge else { return Ok(()) };
        let body = lens::Body { left: 0.0, size: (real.0 as f32, real.1 as f32), up: 0.0, round: ROUND * ui.scale, scale: ui.scale };
        let look = lens::Look {
            tint: [TINT.2, TINT.1, TINT.0].map(|v| (v * 255.0) as u8), cover: cover(self.black, self.light),
            light: [255; 3], edge: 0.5, pen: ui.scale, shine: 0.35, fine: 1.5,
        };
        let f = lens::frame(pane, &body, &look);
        self.rim.2.SetSurface(&ui.gpu.picture(&f.pixels, f.size)?)?;
        self.rim.1.SetInsetsWithValues(f.inset, f.inset, f.inset, f.inset)?;
        self.rim.1.SetInsetScales(f.per)
    }

    pub fn set_black(&mut self, ui: &Ui, black: f32, shot: Option<&mut Shot>) -> Result<()> {
        self.black = black;
        self.show(ui, shot)
    }

    /// Shows what is behind the window. Without a picture there is only black.
    pub fn show(&mut self, ui: &Ui, shot: Option<&mut Shot>) -> Result<()> {
        let Some(shot) = shot.filter(|_| self.black < 1.0) else { return self.see_through(false) };
        #[cfg(windows)]
        {
            self.light = light(&shot.pixels);
            self.image.SetSurface(&ui.gpu.picture(&shot.pixels, shot.size)?)?;
            if !shot.rim.is_empty() {
                self.edge = Some(shot.pane());
            }
            self.polish(ui, shot.real)?;
        }
        #[cfg(not(windows))]
        {
            // A Mac does not say what is there, so it is taken for white.
            self.light = if shot.pixels.is_empty() { 1.0 } else { light(&shot.pixels) };
            self.image.SetSurface(&ui.gpu.picture(&shot.pixels, shot.size)?)?;
        }
        // Where the desktop tells nothing there would only be a hole.
        self.see_through(shot.pixels.is_empty() || shot.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How well white of this strength can be told from what is below it.
    fn contrast(below: [f32; 3], ink: f32) -> f32 {
        let lum = |c: [f32; 3]| {
            let c = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
            0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] + 0.05
        };
        lum(below.map(|v| mix(v, 1.0, ink))) / lum(below)
    }

    #[test]
    fn text_can_be_read_in_front_of_anything() {
        for back in [[1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [1.0, 0.9, 0.0], [0.35, 0.78, 1.0]] {
            let bright = back[0] * 0.213 + back[1] * 0.715 + back[2] * 0.072;
            for black in [0.0, 0.25, 0.5, 1.0] {
                let over = cover(black, bright);
                let tint = [TINT.0, TINT.1, TINT.2];
                let below: [f32; 3] = std::array::from_fn(|i| mix(back[i], tint[i], over));
                assert!(contrast(below, 1.0) > 4.5, "{back:?} {black}: {}", contrast(below, 1.0));
                if black >= 0.5 {
                    assert!(contrast(below, QUIET) > 4.5, "{back:?} {black}: {}", contrast(below, QUIET));
                }
            }
        }
    }

    #[test]
    fn black_hides_all_of_it() {
        assert_eq!(cover(1.0, 0.0), 1.0);
        assert!(cover(0.0, 0.0) < cover(0.5, 0.0) && cover(0.0, 1.0) > cover(0.0, 0.0));
        assert!((light(&[255, 255, 255, 255, 0, 0, 0, 255]) - 0.5).abs() < 0.01);
    }
}
