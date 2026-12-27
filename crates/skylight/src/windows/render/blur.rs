//! Direct2D effects the compositor can run and animate by itself.

use windows::core::{implement, Error, Interface, Result, GUID, HSTRING, PCWSTR};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::*;
use windows::Win32::Foundation::{E_BOUNDS, E_INVALIDARG};
use windows::Win32::Graphics::Direct2D::{CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation};
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::UI::Composition::*;

/// Property paths to set or animate on a brush. The blur is in physical pixels.
pub const AMOUNT: &str = "Blur.BlurAmount";
pub const COLOUR: &str = "Colour.Saturation";
const SOURCE: &str = "source";

#[derive(Clone, Copy)]
enum Value {
    Number(f32),
    Choice(u32),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    id: GUID,
    name: &'static str,
    /// Name of the first property, the only one that is ever animated.
    first: &'static str,
    values: Vec<Value>,
    // The compositor matches sources by identity, so always return this one.
    source: UiThread<IGraphicsEffectSource>,
}

/// COM pointer only ever touched on the compositor's own (UI) thread.
struct UiThread<T>(T);
unsafe impl<T> Send for UiThread<T> {}
unsafe impl<T> Sync for UiThread<T> {}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.into())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        unsafe {
            if name.to_string().ok().as_deref() != Some(self.first) {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match self.values.get(index as usize) {
            Some(Value::Number(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(Value::Choice(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            None => Err(Error::from_hresult(E_BOUNDS)),
        }
    }
    fn GetSource(&self, _: u32) -> Result<IGraphicsEffectSource> {
        Ok(self.source.0.clone())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// `hard` keeps the edges solid, for something that fills its space.
fn blur(hard: bool, source: IGraphicsEffectSource) -> IGraphicsEffect {
    Effect {
        id: CLSID_D2D1GaussianBlur,
        name: "Blur",
        first: "BlurAmount",
        // Standard deviation, balanced quality, border.
        values: vec![Value::Number(0.0), Value::Choice(1), Value::Choice(hard as u32)],
        source: UiThread(source),
    }
    .into()
}

fn source() -> Result<IGraphicsEffectSource> {
    CompositionEffectSourceParameter::Create(&SOURCE.into())?.cast()
}

fn animatable(names: &[&str]) -> windows::Foundation::Collections::IIterable<HSTRING> {
    names.iter().map(|n| HSTRING::from(*n)).collect::<Vec<_>>().into()
}

pub fn factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    compositor.CreateEffectFactoryWithProperties(&blur(false, source()?), &animatable(&[AMOUNT]))
}

/// Blur with solid edges and adjustable colour, for what is behind the views.
pub fn backdrop(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    let effect: IGraphicsEffect = Effect {
        id: CLSID_D2D1Saturation,
        name: "Colour",
        first: "Saturation",
        values: vec![Value::Number(1.0)],
        source: UiThread(blur(true, source()?).cast()?),
    }
    .into();
    compositor.CreateEffectFactoryWithProperties(&effect, &animatable(&[AMOUNT, COLOUR]))
}

pub fn brush<T: Interface>(factory: &CompositionEffectFactory, source: &T) -> Result<CompositionEffectBrush> {
    let brush = factory.CreateBrush()?;
    brush.SetSourceParameter(&SOURCE.into(), &source.cast::<CompositionBrush>()?)?;
    Ok(brush)
}
