//! Outlines the compositor can fill, stroke and clip with.

use tiny_skia::PathBuilder;
use windows::core::{Error, Result};
use windows::UI::Composition::*;

/// The corner between the edge of the screen and one side of the notch, in a
/// box of `side` pixels. `left` is the one left of the notch. With `edge` only
/// the curve, to draw the outline along it. A `cut` one goes straight across.
pub fn corner(c: &Compositor, side: f32, left: bool, edge: bool, cut: bool) -> Result<CompositionPathGeometry> {
    let at = |x: f32| if left { x } else { side - x };
    // How far the handles of a quarter circle reach.
    let k = side * 0.552_285;
    let mut p = PathBuilder::new();
    p.move_to(at(0.0), 0.0);
    if cut {
        p.line_to(at(side), side);
    } else {
        p.cubic_to(at(k), 0.0, at(side), side - k, at(side), side);
    }
    if !edge {
        p.line_to(at(side), 0.0);
        p.close();
    }
    c.CreatePathGeometryWithPath(p.finish().ok_or_else(|| Error::new("a corner without size"))?)
}
