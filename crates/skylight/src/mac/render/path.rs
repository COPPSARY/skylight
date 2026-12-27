//! Outlines the compositor can fill, stroke and clip with.

use windows::core::Result;
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::UI::Composition::*;

/// The corner between the edge of the screen and one side of the notch, in a
/// box of `side`. `left` is the one left of the notch. With `edge` only the
/// curve, to draw the outline along it. A `cut` one goes straight across.
pub fn corner(c: &Compositor, side: f32, left: bool, edge: bool, cut: bool) -> Result<CompositionPathGeometry> {
    unsafe {
        let path = ID2D1Factory.CreatePathGeometry()?;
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
        c.CreatePathGeometryFrom(path.retained())
    }
}
