//! Drawing in software with `tiny-skia`, only when content changes.

use super::text::Text;
use std::cell::{Cell, RefCell};
use tiny_skia::*;
use windows::core::{Error, Result};
use windows::UI::Composition::{CompositionDrawingSurface, Compositor};

/// What draw callbacks draw on: a picture and its coordinate system.
pub struct Dc {
    pixels: RefCell<Pixmap>,
    /// From DIPs to pixels.
    at: Transform,
}

#[derive(Clone, Copy)]
pub enum Brush {
    Plain([f32; 4]),
    /// Fades out from a point, in DIPs, towards a radius.
    Glow { at: (f32, f32), radius: f32, rgba: [f32; 4] },
}

impl Brush {
    /// `local` is what will be drawn's own way into DIPs.
    pub fn paint(&self, local: Transform) -> Paint<'static> {
        let ink = |[r, g, b, a]: [f32; 4], part: f32| {
            let v = |v: f32| v.clamp(0.0, 1.0);
            Color::from_rgba(v(r), v(g), v(b), v(a * part)).unwrap_or(Color::TRANSPARENT)
        };
        let shader = match *self {
            Self::Plain(rgba) => Shader::SolidColor(ink(rgba, 1.0)),
            Self::Glow { at, radius, rgba } => {
                let spot = Point::from_xy(at.0, at.1);
                let stops = [(0.0, 1.0), (0.35, 0.85), (1.0, 0.0)].map(|(at, part)| GradientStop::new(at, ink(rgba, part)));
                let back = local.invert().unwrap_or_default();
                RadialGradient::new(spot, spot, radius, stops.into(), SpreadMode::Pad, back)
                    .unwrap_or(Shader::SolidColor(Color::TRANSPARENT))
            }
        };
        Paint { shader, anti_alias: true, ..Default::default() }
    }
}

impl Dc {
    pub fn transform(&self) -> Transform {
        self.at
    }

    pub fn size(&self) -> (u32, u32) {
        let p = self.pixels.borrow();
        (p.width(), p.height())
    }

    /// `local` maps the path into DIPs.
    pub fn fill(&self, path: &Path, paint: &Paint, rule: FillRule, local: Transform, mask: Option<&Mask>) {
        self.pixels.borrow_mut().fill_path(path, paint, rule, self.at.pre_concat(local), mask);
    }

    pub fn stroke(&self, path: &Path, brush: &Brush, pen: f32, local: Transform) {
        // A pen of no width would be drawn as a hairline.
        if pen > 0.0 {
            let stroke = Stroke { width: pen, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.pixels.borrow_mut().stroke_path(path, &brush.paint(local), &stroke, self.at.pre_concat(local), None);
        }
    }

    /// Draws a ready picture; `local` maps its pixels into DIPs.
    pub fn picture(&self, picture: PixmapRef, local: Transform, mask: Option<&Mask>) {
        let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        self.pixels.borrow_mut().draw_pixmap(0, 0, picture, &paint, self.at.pre_concat(local), mask);
    }
}

fn surface(width: u32, height: u32) -> Result<Pixmap> {
    Pixmap::new(width.max(1), height.max(1)).ok_or_else(|| Error::new("picture too large"))
}

fn surface_mask(of: &Pixmap) -> Result<Mask> {
    Mask::new(of.width(), of.height()).ok_or_else(|| Error::new("picture too large"))
}

/// A premultiplied BGRA image as a picture.
fn bitmap(pixels: &[u8], (w, h): (u32, u32)) -> Result<Pixmap> {
    let mut out = surface(w, h)?;
    for (to, from) in out.data_mut().chunks_exact_mut(4).zip(pixels.chunks_exact(4)) {
        to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
    }
    Ok(out)
}

pub struct Gpu {
    drew: Cell<bool>,
}

impl Gpu {
    pub fn new(_: &Compositor) -> Result<Self> {
        Ok(Self { drew: Cell::new(false) })
    }

    /// Draws once into a new surface. `size` is in DIPs.
    pub fn surface(
        &self,
        size: (f32, f32),
        scale: f32,
        draw: impl FnOnce(&Dc) -> Result<()>,
    ) -> Result<CompositionDrawingSurface> {
        self.part((0.0, 0.0), size, scale, draw)
    }

    /// Only the part of a drawing that starts at `from`, so that it takes no more
    /// memory than what is in it.
    pub fn part(
        &self,
        from: (f32, f32),
        size: (f32, f32),
        scale: f32,
        draw: impl FnOnce(&Dc) -> Result<()>,
    ) -> Result<CompositionDrawingSurface> {
        self.drew.set(true);
        let pixels = surface((size.0 * scale).ceil() as u32, (size.1 * scale).ceil() as u32)?;
        let dc = Dc { pixels: RefCell::new(pixels), at: Transform::from_scale(scale, scale).pre_translate(-from.0, -from.1) };
        draw(&dc)?;
        Ok(CompositionDrawingSurface::new(dc.pixels.into_inner()))
    }

    /// Surface holding a square premultiplied BGRA image.
    pub fn image(&self, pixels: &[u8], side: u32) -> Result<CompositionDrawingSurface> {
        Ok(CompositionDrawingSurface::new(bitmap(pixels, (side, side))?))
    }

    /// The same for an image of any shape.
    pub fn picture(&self, pixels: &[u8], size: (u32, u32)) -> Result<CompositionDrawingSurface> {
        Ok(CompositionDrawingSurface::new(bitmap(pixels, size)?))
    }

    /// Whether other pixels were put into a surface that is there already. Here a
    /// new one costs no more.
    pub fn again(&self, _: &CompositionDrawingSurface, _: &[u8], _: (u32, u32)) -> Result<bool> {
        Ok(false)
    }

    /// Draws the image cut to a circle.
    pub fn circle(&self, dc: &Dc, pixels: &[u8], side: u32, at: (f32, f32), radius: f32) -> Result<()> {
        self.rounded(dc, pixels, side, at, radius * 2.0, radius)
    }

    /// Draws the image `size` wide around `(x, y)` with rounded corners.
    pub fn rounded(
        &self, dc: &Dc, pixels: &[u8], side: u32, (x, y): (f32, f32), size: f32, radius: f32,
    ) -> Result<()> {
        let image = bitmap(pixels, (side, side))?;
        let (zoom, left, top) = (size / side as f32, x - size / 2.0, y - size / 2.0);
        let place = Transform::from_translate(left, top).pre_scale(zoom, zoom);
        let paint = Paint {
            shader: Pattern::new(image.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, place),
            anti_alias: true,
            ..Default::default()
        };
        if let Some(path) = rounded(left, top, size, size, radius) {
            dc.fill(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
        Ok(())
    }

    /// Pixels of a picture for one of the screen as the compositor counts them.
    pub fn fine(&self) -> f32 {
        1.0
    }

    /// True when something was drawn since the last call.
    pub fn drew(&self) -> bool {
        self.drew.replace(false)
    }

    /// There is no driver that would keep anything.
    pub fn trim(&self) {}
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let r = r.clamp(0.0, w.min(h) / 2.0);
    let k = r * 0.552_285;
    let (right, bottom) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(right - r, y);
    p.cubic_to(right - r + k, y, right, y + r - k, right, y + r);
    p.line_to(right, bottom - r);
    p.cubic_to(right, bottom - r + k, right - r + k, bottom, right - r, bottom);
    p.line_to(x + r, bottom);
    p.cubic_to(x + r - k, bottom, x, bottom - r + k, x, bottom - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish()
}

/// What a draw callback gets: the target plus text and colour helpers.
pub struct Canvas<'a> {
    pub dc: &'a Dc,
    pub text: &'a Text,
}

impl Canvas<'_> {
    pub fn color(&self, (r, g, b): (f32, f32, f32), a: f32) -> Result<Brush> {
        Ok(Brush::Plain([r, g, b, a]))
    }
    /// Covers everything drawn so far with one colour.
    pub fn fill(&self, (r, g, b): (f32, f32, f32)) {
        self.dc.pixels.borrow_mut().fill(Color::from_rgba(r, g, b, 1.0).unwrap_or(Color::BLACK));
    }
    pub fn white(&self, a: f32) -> Result<Brush> {
        self.color(crate::theme::ink(), a)
    }
    /// A spot of colour that fades out towards `radius`.
    pub fn glow(&self, at: (f32, f32), radius: f32, (r, g, b): (f32, f32, f32), a: f32) -> Result<Brush> {
        Ok(Brush::Glow { at, radius, rgba: [r, g, b, a] })
    }
    pub fn disc(&self, (x, y): (f32, f32), radius: f32, brush: &Brush) {
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            self.dc.fill(&path, &brush.paint(Transform::identity()), FillRule::Winding, Transform::identity(), None);
        }
    }
    /// Box (x, y, width, height) with fully round ends.
    pub fn pill(&self, area: (f32, f32, f32, f32), brush: &Brush) {
        self.card(area, area.3 / 2.0, brush);
    }
    /// Its outline.
    pub fn frame(&self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, pen: f32, brush: &Brush) {
        if let Some(path) = rounded(x, y, w, h, radius) {
            self.dc.stroke(&path, brush, pen, Transform::identity());
        }
    }
    /// Draws, but nothing outside of a box (x, y, width, height).
    pub fn within(&self, (x, y, w, h): (f32, f32, f32, f32), draw: impl FnOnce(&Self) -> Result<()>) -> Result<()> {
        // Drawn on the side first, then only the part inside is put back.
        let before = self.dc.pixels.borrow().clone();
        draw(self)?;
        let mut pixels = self.dc.pixels.borrow_mut();
        let drawn = std::mem::replace(&mut *pixels, before);
        let Some(area) = Rect::from_xywh(x, y, w, h) else { return Ok(()) };
        let mut mask = surface_mask(&pixels)?;
        mask.fill_path(&PathBuilder::from_rect(area), FillRule::Winding, true, self.dc.at);
        let parts = drawn.data().as_chunks::<4>().0.iter().zip(mask.data());
        for (to, (from, part)) in pixels.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(parts) {
            let part = u16::from(*part);
            for (to, from) in to.iter_mut().zip(from) {
                *to = ((u16::from(*from) * part + u16::from(*to) * (255 - part)) / 255) as u8;
            }
        }
        Ok(())
    }
    /// Box with corners of any radius.
    pub fn card(&self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, brush: &Brush) {
        if let Some(path) = rounded(x, y, w, h, radius) {
            self.dc.fill(&path, &brush.paint(Transform::identity()), FillRule::Winding, Transform::identity(), None);
        }
    }
    /// Straight line with round ends.
    pub fn line(&self, a: (f32, f32), b: (f32, f32), pen: f32, brush: &Brush) -> Result<()> {
        let mut p = PathBuilder::new();
        p.move_to(a.0, a.1);
        p.line_to(b.0, b.1);
        if let Some(path) = p.finish() {
            self.dc.stroke(&path, brush, pen, Transform::identity());
        }
        Ok(())
    }
    /// Clockwise from the top, `part` of a full circle, with round ends.
    pub fn arc(&self, (x, y): (f32, f32), radius: f32, pen: f32, part: f32, brush: &Brush) -> Result<()> {
        let path = if part >= 0.999 {
            PathBuilder::from_circle(x, y, radius)
        } else {
            let steps = (part * 96.0).ceil().max(2.0) as usize;
            let mut p = PathBuilder::new();
            p.move_to(x, y - radius);
            for i in 1..=steps {
                let (sin, cos) = (part * std::f32::consts::TAU * i as f32 / steps as f32).sin_cos();
                p.line_to(x + radius * sin, y - radius * cos);
            }
            p.finish()
        };
        if let Some(path) = path {
            self.dc.stroke(&path, brush, pen, Transform::identity());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_changes_outside_of_a_box() {
        let text = Text::new(None).unwrap();
        let dc = Dc { pixels: RefCell::new(surface(60, 20).unwrap()), at: Transform::identity() };
        let c = Canvas { dc: &dc, text: &text };
        c.fill((0.0, 0.0, 1.0));
        c.within((10.0, 0.0, 20.0, 20.0), |c| {
            c.disc((20.0, 10.0), 50.0, &c.color((1.0, 0.0, 0.0), 1.0)?);
            Ok(())
        })
        .unwrap();
        let picture = dc.pixels.borrow();
        let at = |x| { let p = picture.pixel(x, 10).unwrap(); (p.red(), p.blue(), p.alpha()) };
        assert_eq!([at(2), at(9), at(10), at(29), at(30), at(58)], [
            (0, 255, 255), (0, 255, 255), (255, 0, 255), (255, 0, 255), (0, 255, 255), (0, 255, 255),
        ]);
    }
}
