//! The drawing calls of Direct2D that the island makes, on a Core Graphics
//! bitmap whose origin is at the top left.

use crate::cf::{self, CGAffineTransform, CGContextRef};
use crate::types::{Matrix3x2, Result, Vector2};
use std::cell::RefCell;

use common::*;

pub mod common {
    use crate::types::Vector2;

    #[derive(Clone, Copy, Default)]
    pub struct D2D1_COLOR_F {
        pub r: f32,
        pub g: f32,
        pub b: f32,
        pub a: f32,
    }
    #[derive(Clone, Copy, Default)]
    pub struct D2D_RECT_F {
        pub left: f32,
        pub top: f32,
        pub right: f32,
        pub bottom: f32,
    }
    #[derive(Clone, Copy, Default)]
    pub struct D2D_SIZE_F {
        pub width: f32,
        pub height: f32,
    }
    #[derive(Clone, Copy, PartialEq)]
    pub struct D2D1_FIGURE_BEGIN(pub i32);
    pub const D2D1_FIGURE_BEGIN_FILLED: D2D1_FIGURE_BEGIN = D2D1_FIGURE_BEGIN(0);
    pub const D2D1_FIGURE_BEGIN_HOLLOW: D2D1_FIGURE_BEGIN = D2D1_FIGURE_BEGIN(1);
    #[derive(Clone, Copy, PartialEq)]
    pub struct D2D1_FIGURE_END(pub i32);
    pub const D2D1_FIGURE_END_OPEN: D2D1_FIGURE_END = D2D1_FIGURE_END(0);
    pub const D2D1_FIGURE_END_CLOSED: D2D1_FIGURE_END = D2D1_FIGURE_END(1);
    #[derive(Clone, Copy)]
    pub struct D2D1_BEZIER_SEGMENT {
        pub point1: Vector2,
        pub point2: Vector2,
        pub point3: Vector2,
    }
    #[derive(Clone, Copy)]
    pub struct D2D1_GRADIENT_STOP {
        pub position: f32,
        pub color: D2D1_COLOR_F,
    }
}

#[derive(Clone, Copy, Default)]
pub struct D2D1_ELLIPSE {
    pub point: Vector2,
    pub radiusX: f32,
    pub radiusY: f32,
}
#[derive(Clone, Copy, Default)]
pub struct D2D1_ROUNDED_RECT {
    pub rect: D2D_RECT_F,
    pub radiusX: f32,
    pub radiusY: f32,
}
#[derive(Clone, Copy, PartialEq, Default)]
pub struct D2D1_CAP_STYLE(pub i32);
pub const D2D1_CAP_STYLE_ROUND: D2D1_CAP_STYLE = D2D1_CAP_STYLE(2);
#[derive(Clone, Copy, PartialEq, Default)]
pub struct D2D1_LINE_JOIN(pub i32);
pub const D2D1_LINE_JOIN_ROUND: D2D1_LINE_JOIN = D2D1_LINE_JOIN(2);
#[derive(Clone, Copy, Default)]
pub struct D2D1_STROKE_STYLE_PROPERTIES {
    pub startCap: D2D1_CAP_STYLE,
    pub endCap: D2D1_CAP_STYLE,
    pub lineJoin: D2D1_LINE_JOIN,
    /// The real one has more, which callers leave as they are.
    pub rest: (),
}
#[derive(Clone, Copy, PartialEq)]
pub struct D2D1_SWEEP_DIRECTION(pub i32);
pub const D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE: D2D1_SWEEP_DIRECTION = D2D1_SWEEP_DIRECTION(0);
pub const D2D1_SWEEP_DIRECTION_CLOCKWISE: D2D1_SWEEP_DIRECTION = D2D1_SWEEP_DIRECTION(1);
#[derive(Clone, Copy, PartialEq)]
pub struct D2D1_ARC_SIZE(pub i32);
pub const D2D1_ARC_SIZE_SMALL: D2D1_ARC_SIZE = D2D1_ARC_SIZE(0);
pub const D2D1_ARC_SIZE_LARGE: D2D1_ARC_SIZE = D2D1_ARC_SIZE(1);
#[derive(Clone, Copy)]
pub struct D2D1_ARC_SEGMENT {
    pub point: Vector2,
    pub size: D2D_SIZE_F,
    pub rotationAngle: f32,
    pub sweepDirection: D2D1_SWEEP_DIRECTION,
    pub arcSize: D2D1_ARC_SIZE,
}
#[derive(Clone, Copy, Default)]
pub struct D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
    pub center: Vector2,
    pub gradientOriginOffset: Vector2,
    pub radiusX: f32,
    pub radiusY: f32,
}
pub struct D2D1_GAMMA(pub i32);
pub const D2D1_GAMMA_2_2: D2D1_GAMMA = D2D1_GAMMA(0);
pub struct D2D1_EXTEND_MODE(pub i32);
pub const D2D1_EXTEND_MODE_CLAMP: D2D1_EXTEND_MODE = D2D1_EXTEND_MODE(0);
pub struct D2D1_ANTIALIAS_MODE(pub i32);
pub const D2D1_ANTIALIAS_MODE_PER_PRIMITIVE: D2D1_ANTIALIAS_MODE = D2D1_ANTIALIAS_MODE(0);

/// What shapes are painted with.
pub enum ID2D1Brush {
    Solid(D2D1_COLOR_F),
    /// A spot that fades out around its middle.
    Radial { middle: Vector2, radius: f32, stops: Vec<D2D1_GRADIENT_STOP> },
}

impl ID2D1Brush {
    /// The one colour of a solid brush, or the first of a gradient.
    pub fn color(&self) -> D2D1_COLOR_F {
        match self {
            Self::Solid(c) => *c,
            Self::Radial { stops, .. } => stops.first().map_or_else(Default::default, |s| s.color),
        }
    }
}

pub struct ID2D1SolidColorBrush(ID2D1Brush);
pub struct ID2D1RadialGradientBrush(ID2D1Brush);
pub struct ID2D1GradientStopCollection(Vec<D2D1_GRADIENT_STOP>);

macro_rules! brush {
    ($name:ident) => {
        impl std::ops::Deref for $name {
            type Target = ID2D1Brush;
            fn deref(&self) -> &ID2D1Brush {
                &self.0
            }
        }
    };
}
brush!(ID2D1SolidColorBrush);
brush!(ID2D1RadialGradientBrush);

pub struct ID2D1StrokeStyle {
    round_caps: bool,
    round_joins: bool,
}

/// A path, built through its sink.
pub struct ID2D1PathGeometry(std::rc::Rc<Figures>);

pub struct Figures {
    path: cf::CGPathRef,
    /// Where the pen is.
    at: RefCell<Vector2>,
}

impl Drop for Figures {
    fn drop(&mut self) {
        unsafe { cf::CGPathRelease(self.path) }
    }
}

impl ID2D1PathGeometry {
    pub unsafe fn Open(&self) -> Result<ID2D1GeometrySink> {
        Ok(ID2D1GeometrySink(self.0.clone()))
    }

    /// The path itself, kept by the caller.
    pub fn retained(&self) -> cf::CGPathRef {
        unsafe { cf::CGPathRetain(self.0.path) }
    }
}

pub struct ID2D1GeometrySink(std::rc::Rc<Figures>);

impl ID2D1GeometrySink {
    pub unsafe fn BeginFigure(&self, at: Vector2, _: D2D1_FIGURE_BEGIN) {
        unsafe { cf::CGPathMoveToPoint(self.0.path, std::ptr::null(), at.x as f64, at.y as f64) };
        *self.0.at.borrow_mut() = at;
    }
    pub unsafe fn AddLine(&self, to: Vector2) {
        unsafe { cf::CGPathAddLineToPoint(self.0.path, std::ptr::null(), to.x as f64, to.y as f64) };
        *self.0.at.borrow_mut() = to;
    }
    pub unsafe fn AddBezier(&self, s: &D2D1_BEZIER_SEGMENT) {
        let [a, b, c] = [s.point1, s.point2, s.point3];
        unsafe {
            cf::CGPathAddCurveToPoint(
                self.0.path, std::ptr::null(),
                a.x as f64, a.y as f64, b.x as f64, b.y as f64, c.x as f64, c.y as f64,
            )
        };
        *self.0.at.borrow_mut() = c;
    }
    pub unsafe fn AddArc(&self, arc: &D2D1_ARC_SEGMENT) {
        let from = *self.0.at.borrow();
        let to = arc.point;
        let clockwise = arc.sweepDirection == D2D1_SWEEP_DIRECTION_CLOCKWISE;
        let (middle, radius) = center(
            (from.x as f64, from.y as f64), (to.x as f64, to.y as f64), arc.size.width as f64,
            clockwise, arc.arcSize == D2D1_ARC_SIZE_LARGE,
        );
        let angle = |p: Vector2| (p.y as f64 - middle.1).atan2(p.x as f64 - middle.0);
        // Core Graphics calls a growing angle counter-clockwise, which on a
        // screen with y downward looks clockwise.
        unsafe {
            cf::CGPathAddArc(
                self.0.path, std::ptr::null(), middle.0, middle.1, radius, angle(from), angle(to), !clockwise,
            )
        };
        *self.0.at.borrow_mut() = to;
    }
    pub unsafe fn EndFigure(&self, end: D2D1_FIGURE_END) {
        if end == D2D1_FIGURE_END_CLOSED {
            unsafe { cf::CGPathCloseSubpath(self.0.path) };
        }
    }
    pub unsafe fn Close(&self) -> Result<()> {
        Ok(())
    }
}

/// Middle and radius of the circle that an arc from `a` to `b` lies on.
fn center(a: (f64, f64), b: (f64, f64), radius: f64, clockwise: bool, large: bool) -> ((f64, f64), f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx.hypot(dy).max(1e-9);
    let radius = radius.max(long / 2.0);
    let height = (radius * radius - long * long / 4.0).max(0.0).sqrt();
    let way = if clockwise != large { height } else { -height };
    (((a.0 + b.0) / 2.0 - dy / long * way, (a.1 + b.1) / 2.0 + dx / long * way), radius)
}

pub struct ID2D1Factory;

impl ID2D1Factory {
    pub unsafe fn CreatePathGeometry(&self) -> Result<ID2D1PathGeometry> {
        let path = unsafe { cf::CGPathCreateMutable() };
        Ok(ID2D1PathGeometry(std::rc::Rc::new(Figures { path, at: RefCell::default() })))
    }
    pub unsafe fn CreateStrokeStyle(
        &self, p: &D2D1_STROKE_STYLE_PROPERTIES, _dashes: Option<&[f32]>,
    ) -> Result<ID2D1StrokeStyle> {
        Ok(ID2D1StrokeStyle {
            round_caps: p.startCap == D2D1_CAP_STYLE_ROUND,
            round_joins: p.lineJoin == D2D1_LINE_JOIN_ROUND,
        })
    }
}

pub struct ID2D1RenderTarget {
    context: CGContextRef,
}

impl ID2D1RenderTarget {
    pub unsafe fn CreateGradientStopCollection(
        &self, stops: &[D2D1_GRADIENT_STOP], _: D2D1_GAMMA, _: D2D1_EXTEND_MODE,
    ) -> Result<ID2D1GradientStopCollection> {
        Ok(ID2D1GradientStopCollection(stops.to_vec()))
    }
    pub unsafe fn CreateRadialGradientBrush(
        &self, p: &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, _: Option<&()>, stops: &ID2D1GradientStopCollection,
    ) -> Result<ID2D1RadialGradientBrush> {
        Ok(ID2D1RadialGradientBrush(ID2D1Brush::Radial { middle: p.center, radius: p.radiusX, stops: stops.0.clone() }))
    }
}

pub struct ID2D1DeviceContext {
    target: ID2D1RenderTarget,
    /// From DIPs to the pixels of the bitmap.
    base: CGAffineTransform,
    /// The transform set on top of that.
    now: RefCell<Matrix3x2>,
}

impl std::ops::Deref for ID2D1DeviceContext {
    type Target = ID2D1RenderTarget;
    fn deref(&self) -> &ID2D1RenderTarget {
        &self.target
    }
}

/// `a`, then `b`.
fn then(a: CGAffineTransform, b: CGAffineTransform) -> CGAffineTransform {
    CGAffineTransform {
        a: a.a * b.a + a.b * b.c,
        b: a.a * b.b + a.b * b.d,
        c: a.c * b.a + a.d * b.c,
        d: a.c * b.b + a.d * b.d,
        tx: a.tx * b.a + a.ty * b.c + b.tx,
        ty: a.tx * b.b + a.ty * b.d + b.ty,
    }
}

fn inverse(t: CGAffineTransform) -> CGAffineTransform {
    let det = t.a * t.d - t.b * t.c;
    let det = if det == 0.0 { 1.0 } else { det };
    CGAffineTransform {
        a: t.d / det,
        b: -t.b / det,
        c: -t.c / det,
        d: t.a / det,
        tx: (t.c * t.ty - t.d * t.tx) / det,
        ty: (t.b * t.tx - t.a * t.ty) / det,
    }
}

fn rounded(r: D2D_RECT_F, rx: f32, ry: f32) -> (cf::CGRect, f64, f64) {
    let (w, h) = ((r.right - r.left).max(0.0) as f64, (r.bottom - r.top).max(0.0) as f64);
    // Core Graphics refuses corners larger than half a side.
    (cf::rect(r.left as f64, r.top as f64, w, h), (rx as f64).clamp(0.0, w / 2.0), (ry as f64).clamp(0.0, h / 2.0))
}

impl ID2D1DeviceContext {
    /// Draws into `context`, whose transform already goes from DIPs with the
    /// origin at the top left.
    ///
    /// # Safety
    /// `context` outlives what is made here.
    pub unsafe fn new(context: CGContextRef) -> Self {
        let base = unsafe { cf::CGContextGetCTM(context) };
        Self { target: ID2D1RenderTarget { context }, base, now: RefCell::new(IDENTITY) }
    }

    pub fn context(&self) -> CGContextRef {
        self.target.context
    }

    pub unsafe fn GetFactory(&self) -> Result<ID2D1Factory> {
        Ok(ID2D1Factory)
    }

    pub unsafe fn GetTransform(&self, out: &mut Matrix3x2) {
        *out = *self.now.borrow();
    }

    pub unsafe fn SetTransform(&self, m: &Matrix3x2) {
        *self.now.borrow_mut() = *m;
        let m = CGAffineTransform {
            a: m.m11 as f64,
            b: m.m12 as f64,
            c: m.m21 as f64,
            d: m.m22 as f64,
            tx: m.m31 as f64,
            ty: m.m32 as f64,
        };
        unsafe {
            let current = cf::CGContextGetCTM(self.context());
            cf::CGContextConcatCTM(self.context(), then(then(m, self.base), inverse(current)));
        }
    }

    pub unsafe fn CreateSolidColorBrush(&self, c: &D2D1_COLOR_F, _: Option<&()>) -> Result<ID2D1SolidColorBrush> {
        Ok(ID2D1SolidColorBrush(ID2D1Brush::Solid(*c)))
    }

    pub unsafe fn Clear(&self, color: Option<&D2D1_COLOR_F>) {
        let c = color.copied().unwrap_or_default();
        let c2 = self.context();
        unsafe {
            cf::CGContextSaveGState(c2);
            let all = cf::rect(-1e5, -1e5, 2e5, 2e5);
            cf::CGContextClearRect(c2, all);
            if c.a > 0.0 {
                cf::CGContextSetRGBFillColor(c2, c.r as f64, c.g as f64, c.b as f64, c.a as f64);
                cf::CGContextFillRect(c2, all);
            }
            cf::CGContextRestoreGState(c2);
        }
    }

    /// Paints what `outline` puts into the current path.
    fn fill(&self, brush: &ID2D1Brush, outline: impl FnOnce(CGContextRef)) {
        let c = self.context();
        unsafe {
            match brush {
                ID2D1Brush::Solid(k) => {
                    cf::CGContextSetRGBFillColor(c, k.r as f64, k.g as f64, k.b as f64, k.a as f64);
                    outline(c);
                    cf::CGContextFillPath(c);
                }
                ID2D1Brush::Radial { middle, radius, stops } => {
                    cf::CGContextSaveGState(c);
                    outline(c);
                    cf::CGContextClip(c);
                    radial(c, *middle, *radius, stops);
                    cf::CGContextRestoreGState(c);
                }
            }
        }
    }

    fn stroke(&self, brush: &ID2D1Brush, pen: f32, style: Option<&ID2D1StrokeStyle>, outline: impl FnOnce(CGContextRef)) {
        let c = self.context();
        unsafe {
            cf::CGContextSaveGState(c);
            cf::CGContextSetLineWidth(c, pen as f64);
            // 0 is butt or miter, 1 is round.
            cf::CGContextSetLineCap(c, style.is_some_and(|s| s.round_caps) as i32);
            cf::CGContextSetLineJoin(c, style.is_some_and(|s| s.round_joins) as i32);
            match brush {
                ID2D1Brush::Solid(k) => {
                    cf::CGContextSetRGBStrokeColor(c, k.r as f64, k.g as f64, k.b as f64, k.a as f64);
                    outline(c);
                    cf::CGContextStrokePath(c);
                }
                ID2D1Brush::Radial { middle, radius, stops } => {
                    outline(c);
                    cf::CGContextReplacePathWithStrokedPath(c);
                    cf::CGContextClip(c);
                    radial(c, *middle, *radius, stops);
                }
            }
            cf::CGContextRestoreGState(c);
        }
    }

    pub unsafe fn FillEllipse(&self, e: &D2D1_ELLIPSE, brush: &ID2D1Brush) {
        self.fill(brush, |c| unsafe { ellipse(c, e) });
    }

    pub unsafe fn DrawEllipse(
        &self, e: &D2D1_ELLIPSE, brush: &ID2D1Brush, pen: f32, style: Option<&ID2D1StrokeStyle>,
    ) {
        self.stroke(brush, pen, style, |c| unsafe { ellipse(c, e) });
    }

    pub unsafe fn FillRoundedRectangle(&self, r: &D2D1_ROUNDED_RECT, brush: &ID2D1Brush) {
        let (rect, rx, ry) = rounded(r.rect, r.radiusX, r.radiusY);
        // A square one needs no outline made, and pixel art is made of thousands.
        if let (ID2D1Brush::Solid(k), true) = (brush, rx == 0.0 && ry == 0.0) {
            let c = self.context();
            unsafe {
                cf::CGContextSetRGBFillColor(c, k.r as f64, k.g as f64, k.b as f64, k.a as f64);
                cf::CGContextFillRect(c, rect);
            }
            return;
        }
        self.fill(brush, |c| unsafe { round_rect(c, rect, rx, ry) });
    }

    pub unsafe fn DrawRoundedRectangle(
        &self, r: &D2D1_ROUNDED_RECT, brush: &ID2D1Brush, pen: f32, style: Option<&ID2D1StrokeStyle>,
    ) {
        let (rect, rx, ry) = rounded(r.rect, r.radiusX, r.radiusY);
        self.stroke(brush, pen, style, |c| unsafe { round_rect(c, rect, rx, ry) });
    }

    pub unsafe fn DrawLine(
        &self, a: Vector2, b: Vector2, brush: &ID2D1Brush, pen: f32, style: &ID2D1StrokeStyle,
    ) {
        self.stroke(brush, pen, Some(style), |c| unsafe {
            let path = cf::CGPathCreateMutable();
            cf::CGPathMoveToPoint(path, std::ptr::null(), a.x as f64, a.y as f64);
            cf::CGPathAddLineToPoint(path, std::ptr::null(), b.x as f64, b.y as f64);
            cf::CGContextAddPath(c, path);
            cf::CGPathRelease(path);
        });
    }

    pub unsafe fn FillGeometry(&self, shape: &ID2D1PathGeometry, brush: &ID2D1Brush, _: Option<&ID2D1Brush>) {
        self.fill(brush, |c| unsafe { cf::CGContextAddPath(c, shape.0.path) });
    }

    pub unsafe fn DrawGeometry(
        &self, shape: &ID2D1PathGeometry, brush: &ID2D1Brush, pen: f32, style: &ID2D1StrokeStyle,
    ) {
        self.stroke(brush, pen, Some(style), |c| unsafe { cf::CGContextAddPath(c, shape.0.path) });
    }

    pub unsafe fn PushAxisAlignedClip(&self, r: &D2D_RECT_F, _: D2D1_ANTIALIAS_MODE) {
        let (rect, ..) = rounded(*r, 0.0, 0.0);
        unsafe {
            cf::CGContextSaveGState(self.context());
            cf::CGContextClipToRect(self.context(), rect);
        }
    }

    pub unsafe fn PopAxisAlignedClip(&self) {
        unsafe { cf::CGContextRestoreGState(self.context()) };
        // The state that came back may have an older transform.
        let now = *self.now.borrow();
        unsafe { self.SetTransform(&now) };
    }
}

const IDENTITY: Matrix3x2 = Matrix3x2 { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, m31: 0.0, m32: 0.0 };

unsafe fn ellipse(c: CGContextRef, e: &D2D1_ELLIPSE) {
    let (rx, ry) = (e.radiusX as f64, e.radiusY as f64);
    unsafe {
        let path = cf::CGPathCreateMutable();
        let area = cf::rect(e.point.x as f64 - rx, e.point.y as f64 - ry, rx * 2.0, ry * 2.0);
        cf::CGPathAddEllipseInRect(path, std::ptr::null(), area);
        cf::CGContextAddPath(c, path);
        cf::CGPathRelease(path);
    }
}

unsafe fn round_rect(c: CGContextRef, rect: cf::CGRect, rx: f64, ry: f64) {
    unsafe {
        let path = cf::CGPathCreateMutable();
        cf::CGPathAddRoundedRect(path, std::ptr::null(), rect, rx, ry);
        cf::CGContextAddPath(c, path);
        cf::CGPathRelease(path);
    }
}

unsafe fn radial(c: CGContextRef, middle: Vector2, radius: f32, stops: &[D2D1_GRADIENT_STOP]) {
    let colors: Vec<f64> =
        stops.iter().flat_map(|s| [s.color.r, s.color.g, s.color.b, s.color.a].map(|v| v as f64)).collect();
    let places: Vec<f64> = stops.iter().map(|s| s.position as f64).collect();
    let at = cf::CGPoint { x: middle.x as f64, y: middle.y as f64 };
    unsafe {
        let gradient = cf::CGGradientCreateWithColorComponents(cf::srgb(), colors.as_ptr(), places.as_ptr(), stops.len());
        cf::CGContextDrawRadialGradient(c, gradient, at, 0.0, at, radius as f64, 0);
        cf::CGGradientRelease(gradient);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_quarter_circle_finds_its_middle() {
        let ((x, y), r) = super::center((0.0, -10.0), (10.0, 0.0), 10.0, true, false);
        assert!((x.abs() + y.abs()) < 1e-9 && r == 10.0);
        let ((x, y), _) = super::center((0.0, -10.0), (10.0, 0.0), 10.0, false, false);
        assert!((x - 10.0).abs() < 1e-9 && (y + 10.0).abs() < 1e-9);
    }
}
