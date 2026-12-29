//! The helpers a draw callback works with.

use windows::core::Result;
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

/// What a draw callback gets: the target plus text and colour helpers.
pub struct Canvas<'a> {
    pub dc: &'a ID2D1DeviceContext,
}

impl Canvas<'_> {
    pub fn color(&self, (r, g, b): (f32, f32, f32), a: f32) -> Result<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None) }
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
}
