//! Blur and colour that Core Animation applies to a layer by itself.

use windows::core::{Interface, Result};
use windows::UI::Composition::*;

/// Property paths to set or animate on a brush.
pub const AMOUNT: &str = "Blur.BlurAmount";
pub const COLOUR: &str = "Colour.Saturation";
const SOURCE: &str = "source";

pub fn factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    compositor.CreateBlurFactory(false)
}

/// Blur with adjustable colour, for what is behind the views.
pub fn backdrop(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    compositor.CreateBlurFactory(true)
}

pub fn brush<T: Interface + skylight_mac::Wrap>(
    factory: &CompositionEffectFactory,
    source: &T,
) -> Result<CompositionEffectBrush> {
    let brush = factory.CreateBrush()?;
    brush.SetSourceParameter(&SOURCE.into(), &source.cast::<CompositionBrush>()?)?;
    Ok(brush)
}
