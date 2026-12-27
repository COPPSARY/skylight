//! The helpers a draw callback works with. Windows draws this way, and so does
//! the Mac layer, which offers the same Direct2D calls.

use crate::render::text::Text;
use windows::core::Result;
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

/// What a draw callback gets: the target plus text and colour helpers.
pub struct Canvas<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub text: &'a Text,
}

impl Canvas<'_> {
    /// Covers everything drawn so far with one colour.
    pub fn fill(&self, (r, g, b): (f32, f32, f32)) {
        unsafe { self.dc.Clear(Some(&D2D1_COLOR_F { r, g, b, a: 1.0 })) };
    }
    /// Draws, but nothing outside of a box (x, y, width, height).
    pub fn within(&self, (x, y, w, h): (f32, f32, f32, f32), draw: impl FnOnce(&Self) -> Result<()>) -> Result<()> {
        let rect = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe { self.dc.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        let done = draw(self);
        unsafe { self.dc.PopAxisAlignedClip() };
        done
    }
    pub fn color(&self, (r, g, b): (f32, f32, f32), a: f32) -> Result<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None) }
    }
    pub fn white(&self, a: f32) -> Result<ID2D1SolidColorBrush> {
        self.color(crate::theme::ink(), a)
    }
    /// A spot of colour that fades out towards `radius`.
    pub fn glow(&self, (x, y): (f32, f32), radius: f32, (r, g, b): (f32, f32, f32), a: f32) -> Result<ID2D1RadialGradientBrush> {
        let stop = |position, a| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r, g, b, a } };
        let spot = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { x, y },
            radiusX: radius,
            radiusY: radius,
            ..Default::default()
        };
        unsafe {
            let base: &ID2D1RenderTarget = self.dc;
            let stops = base.CreateGradientStopCollection(
                &[stop(0.0, a), stop(0.35, a * 0.85), stop(1.0, 0.0)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP,
            )?;
            base.CreateRadialGradientBrush(&spot, None, &stops)
        }
    }
    pub fn disc(&self, (x, y): (f32, f32), radius: f32, brush: &ID2D1SolidColorBrush) {
        let area = D2D1_ELLIPSE { point: Vector2 { x, y }, radiusX: radius, radiusY: radius };
        unsafe { self.dc.FillEllipse(&area, brush) };
    }
    /// Box (x, y, width, height) with fully round ends.
    pub fn pill(&self, (x, y, w, h): (f32, f32, f32, f32), brush: &ID2D1SolidColorBrush) {
        let rect = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        let shape = D2D1_ROUNDED_RECT { rect, radiusX: h / 2.0, radiusY: h / 2.0 };
        unsafe { self.dc.FillRoundedRectangle(&shape, brush) };
    }
    /// Box with corners of any radius.
    pub fn card(&self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, brush: &ID2D1SolidColorBrush) {
        let rect = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }, brush) };
    }
    /// Its outline.
    pub fn frame(&self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, pen: f32, brush: &ID2D1SolidColorBrush) {
        let rect = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }, brush, pen, None) };
    }
    /// Straight line with round ends.
    pub fn line(&self, a: (f32, f32), b: (f32, f32), pen: f32, brush: &ID2D1SolidColorBrush) -> Result<()> {
        unsafe { self.dc.DrawLine(Vector2 { x: a.0, y: a.1 }, Vector2 { x: b.0, y: b.1 }, brush, pen, &self.round()?) };
        Ok(())
    }
    fn round(&self) -> Result<ID2D1StrokeStyle> {
        let ends = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            ..Default::default()
        };
        unsafe { self.dc.GetFactory()?.CreateStrokeStyle(&ends, None) }
    }
    /// Clockwise from the top, `part` of a full circle, with round ends.
    pub fn arc(
        &self, (x, y): (f32, f32), radius: f32, pen: f32, part: f32, brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        unsafe {
            if part >= 0.999 {
                let area = D2D1_ELLIPSE { point: Vector2 { x, y }, radiusX: radius, radiusY: radius };
                self.dc.DrawEllipse(&area, brush, pen, None);
                return Ok(());
            }
            let factory = self.dc.GetFactory()?;
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let (sin, cos) = (part * std::f32::consts::TAU).sin_cos();
            sink.BeginFigure(Vector2 { x, y: y - radius }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { x: x + radius * sin, y: y - radius * cos },
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if part > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.dc.DrawGeometry(&path, brush, pen, &self.round()?);
        }
        Ok(())
    }
}
