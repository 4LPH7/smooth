//! Minimal effect graph nodes for `CompositionEffectFactory`: the compositor only needs to be
//! told which Direct2D effect it is and what its properties are.
use std::cell::Cell;
use windows::core::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows_collections::{IIterable, IIterable_Impl, IIterator, IIterator_Impl};

/// Minimal `IIterable<HSTRING>` for `Compositor::CreateEffectFactoryWithProperties`.
#[implement(IIterable<HSTRING>)]
struct Names(Vec<HSTRING>);

#[implement(IIterator<HSTRING>)]
struct NamesIter {
    items: Vec<HSTRING>,
    idx: Cell<usize>,
}

pub fn prop_names(items: &[&'static str]) -> IIterable<HSTRING> {
    Names(items.iter().map(|s| HSTRING::from(*s)).collect()).into()
}

impl IIterable_Impl<HSTRING> for Names_Impl {
    fn First(&self) -> Result<IIterator<HSTRING>> {
        Ok(NamesIter { items: self.0.clone(), idx: Cell::new(0) }.into())
    }
}

impl IIterator_Impl<HSTRING> for NamesIter_Impl {
    fn Current(&self) -> Result<HSTRING> {
        self.items.get(self.idx.get()).cloned().ok_or_else(|| E_INVALIDARG.into())
    }
    fn HasCurrent(&self) -> Result<bool> {
        Ok(self.idx.get() < self.items.len())
    }
    fn MoveNext(&self) -> Result<bool> {
        let next = self.idx.get() + 1;
        self.idx.set(next);
        Ok(next < self.items.len())
    }
    fn GetMany(&self, out: &mut [HSTRING]) -> Result<u32> {
        let start = self.idx.get();
        let mut n = 0usize;
        while start + n < self.items.len() && n < out.len() {
            out[n] = self.items[start + n].clone();
            n += 1;
        }
        self.idx.set(start + n);
        Ok(n as u32)
    }
}

pub enum Value {
    F32(f32),
    U32(u32),
    Bool(bool),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
pub struct Effect {
    id: GUID,
    name: &'static str,
    mapping: &'static [(&'static str, u32)],
    values: Vec<Value>,
    sources: Vec<IGraphicsEffectSource>,
}

impl Effect {
    fn single(id: GUID, values: Vec<Value>, source: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id, name: "", mapping: &[], values, sources: vec![source] }.into()
    }
    pub fn saturation(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
        Self::single(CLSID_D2D1Saturation, vec![Value::F32(amount)], source)
    }
    pub fn contrast(source: IGraphicsEffectSource, amount: f32, clamp_input: bool) -> IGraphicsEffect {
        // D2D1_CONTRAST_PROP: 0 = contrast (-1..1), 1 = clamp input.
        Self::single(CLSID_D2D1Contrast, vec![Value::F32(amount), Value::Bool(clamp_input)], source)
    }
    pub fn exposure(source: IGraphicsEffectSource, value: f32) -> IGraphicsEffect {
        // D2D1_EXPOSURE_PROP: 0 = exposure value (-20..20).
        Self::single(CLSID_D2D1Exposure, vec![Value::F32(value)], source)
    }
    pub fn blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        // Deviation, optimisation (balanced), border (hard: no transparent edge creeping in).
        Self::single(CLSID_D2D1GaussianBlur, vec![Value::F32(sigma), Value::U32(1), Value::U32(1)], source)
    }
    /// Named blur whose `BlurAmount` (D2D1 standard deviation, prop 0) can be animated by the compositor.
    pub fn blur_named(name: &'static str, source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1GaussianBlur, name, mapping: &[("BlurAmount", 0)], values: vec![Value::F32(sigma), Value::U32(1), Value::U32(1)], sources: vec![source] }.into()
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.name))
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}
impl IGraphicsEffectSource_Impl for Effect_Impl {}
impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    fn GetNamedPropertyMapping(&self, name: &PCWSTR, index: *mut u32, mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        if index.is_null() || mapping.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let wanted = unsafe { name.to_string().map_err(|_| E_INVALIDARG)? };
        let Some((_, i)) = self.mapping.iter().find(|(k, _)| *k == wanted) else {
            return Err(E_INVALIDARG.into());
        };
        unsafe {
            *index = *i;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        match self.values.get(i as usize) {
            Some(Value::F32(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(Value::U32(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            Some(Value::Bool(v)) => PropertyValue::CreateBoolean(*v)?.cast(),
            None => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        self.sources.get(i as usize).cloned().ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, RoInitialize, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, RO_INIT_SINGLETHREADED};
    use windows::UI::Composition::{CompositionEffectSourceParameter, CompositionGetValueStatus, Compositor};

    #[test]
    fn compositor_accepts_optical_effect_graphs() {
        let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }) }
                .expect("dispatcher queue");
        let c = Compositor::new().expect("compositor");

        let src = || CompositionEffectSourceParameter::Create(h!("s")).unwrap().cast::<IGraphicsEffectSource>().unwrap();
        let sat = Effect::saturation(src(), 1.72);
        let grade = Effect::exposure(Effect::contrast(sat.cast().unwrap(), 0.10, false).cast().unwrap(), 0.05);
        assert!(c.CreateEffectFactory(&sat).is_ok(), "saturation");
        assert!(c.CreateEffectFactory(&Effect::contrast(src(), 0.10, false)).is_ok(), "contrast");
        assert!(c.CreateEffectFactory(&Effect::exposure(src(), 0.05)).is_ok(), "exposure");
        assert!(c.CreateEffectFactory(&grade).is_ok(), "optical grade chain");

        let anim_blur = Effect::blur_named("Blur", src(), 12.0);
        let props = prop_names(&["Blur.BlurAmount"]);
        let factory = c.CreateEffectFactoryWithProperties(&anim_blur, &props).expect("animatable blur factory");
        let brush = factory.CreateBrush().expect("animatable blur brush");
        let backdrop = c.CreateBackdropBrush().expect("backdrop brush");
        brush.SetSourceParameter(h!("s"), &backdrop).expect("bind backdrop");
        let mut val = 0.0f32;
        assert_eq!(brush.Properties().unwrap().TryGetScalar(h!("Blur.BlurAmount"), &mut val).unwrap(), CompositionGetValueStatus::Succeeded);
        assert!((val - 12.0).abs() < 0.01, "expected 12.0, got {val}");
    }
}
