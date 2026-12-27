//! The effects the compositor can run and animate by itself. The software
//! renderer knows them by the brush, so there is nothing to describe.

use windows::core::{Interface, Result};
use windows::UI::Composition::*;

/// Property paths to set or animate on a brush. The blur is in physical pixels.
pub const AMOUNT: &str = "Blur.BlurAmount";
pub const COLOUR: &str = "Colour.Saturation";

pub fn factory(_: &Compositor) -> Result<CompositionEffectFactory> {
    Ok(CompositionEffectFactory { hard: false })
}

/// Blur with solid edges and adjustable colour, for what is behind the views.
pub fn backdrop(_: &Compositor) -> Result<CompositionEffectFactory> {
    Ok(CompositionEffectFactory { hard: true })
}

pub fn brush<T: Interface>(factory: &CompositionEffectFactory, source: &T) -> Result<CompositionEffectBrush> {
    let brush = factory.CreateBrush()?;
    brush.SetSourceParameter(&"source".into(), &source.cast::<CompositionBrush>()?)?;
    Ok(brush)
}
