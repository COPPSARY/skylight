//! Outlines the compositor can fill, stroke and clip with.

use windows::core::{implement, Error, Interface, Ref, Result};
use windows::Foundation::Numerics::Vector2;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::UI::Composition::*;

#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Source(Shared);

/// Never changed after it is closed, and made by a factory for any thread.
struct Shared(ID2D1PathGeometry);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl IGeometrySource2D_Impl for Source_Impl {}

impl IGeometrySource2DInterop_Impl for Source_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        self.0 .0.cast()
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
}

/// The corner between the edge of the screen and one side of the notch, in a
/// box of `side` pixels. `left` is the one left of the notch. With `edge` only
/// the curve, to draw the outline along it. A `cut` one goes straight across.
pub fn corner(c: &Compositor, side: f32, left: bool, edge: bool, cut: bool) -> Result<CompositionPathGeometry> {
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let at = |x: f32, y: f32| Vector2 { x: if left { x } else { side - x }, y };
        sink.BeginFigure(at(0.0, 0.0), if edge { D2D1_FIGURE_BEGIN_HOLLOW } else { D2D1_FIGURE_BEGIN_FILLED });
        let arc = D2D1_ARC_SEGMENT {
            point: at(side, side),
            size: D2D_SIZE_F { width: side, height: side },
            rotationAngle: 0.0,
            sweepDirection: if left { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        if cut { sink.AddLine(arc.point) } else { sink.AddArc(&arc) }
        if !edge {
            sink.AddLine(at(side, 0.0));
        }
        sink.EndFigure(if edge { D2D1_FIGURE_END_OPEN } else { D2D1_FIGURE_END_CLOSED });
        sink.Close()?;
        let source: IGeometrySource2D = Source(Shared(path)).into();
        c.CreatePathGeometryWithPath(&CompositionPath::Create(&source)?)
    }
}
