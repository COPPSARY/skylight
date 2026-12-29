//! What sound comes out of, and how loud each app is.

use crate::desk;
use serde_json::{json, Value};
use windows::core::{interface, Interface, Result, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::*;

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// Takes the text over, and frees what Windows made for it.
fn owned(text: windows::core::PWSTR) -> String {
    let read = unsafe { text.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    read
}

/// All that sound can come out of, and which one it does.
pub fn speakers() -> Vec<Value> {
    let read = || -> Result<Vec<Value>> {
        unsafe {
            let devices = devices()?;
            let now = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| d.GetId()).map(owned).unwrap_or_default();
            let all = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut out = vec![];
            for i in 0..all.GetCount()? {
                let one = all.Item(i)?;
                let id = owned(one.GetId()?);
                let mut value = one.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?;
                let name = PropVariantToStringAlloc(&value).map(owned).unwrap_or_default();
                let _ = PropVariantClear(&mut value);
                out.push(json!({ "on": id == now, "id": id, "name": name }));
            }
            Ok(out)
        }
    };
    read().unwrap_or_default()
}

/// What Windows' own list of speakers uses. It is not described anywhere.
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

type Any = *const core::ffi::c_void;

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicy: windows::core::IUnknown {
    unsafe fn mix_format(&self, id: PCWSTR, to: Any) -> HRESULT;
    unsafe fn device_format(&self, id: PCWSTR, first: i32, to: Any) -> HRESULT;
    unsafe fn reset_format(&self, id: PCWSTR) -> HRESULT;
    unsafe fn set_format(&self, id: PCWSTR, a: Any, b: Any) -> HRESULT;
    unsafe fn period(&self, id: PCWSTR, first: i32, a: Any, b: Any) -> HRESULT;
    unsafe fn set_period(&self, id: PCWSTR, a: Any) -> HRESULT;
    unsafe fn share(&self, id: PCWSTR, a: Any) -> HRESULT;
    unsafe fn set_share(&self, id: PCWSTR, a: Any) -> HRESULT;
    unsafe fn value(&self, id: PCWSTR, fx: i32, key: Any, to: Any) -> HRESULT;
    unsafe fn set_value(&self, id: PCWSTR, fx: i32, key: Any, to: Any) -> HRESULT;
    unsafe fn pick(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

/// Lets sound come out of another device.
pub fn pick(id: &str) -> Result<()> {
    let id = HSTRING::from(id);
    unsafe {
        let policy: IPolicy = CoCreateInstance(&POLICY, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            policy.pick(PCWSTR(id.as_ptr()), role).ok()?;
        }
    }
    Ok(())
}

fn each(mut f: impl FnMut(&IAudioSessionControl2, &ISimpleAudioVolume, String)) -> Result<()> {
    unsafe {
        let manager: IAudioSessionManager2 = devices()?.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let all = manager.GetSessionEnumerator()?;
        for i in 0..all.GetCount()? {
            let Ok(one) = all.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
            let Ok(volume) = one.cast::<ISimpleAudioVolume>() else { continue };
            // Number 0 is for the sounds of Windows itself.
            if let Some(exe) = one.GetProcessId().ok().filter(|p| *p != 0).and_then(desk::exe) {
                f(&one, &volume, exe);
            }
        }
    }
    Ok(())
}

fn microphone() -> Result<IAudioEndpointVolume> {
    unsafe { devices()?.GetDefaultAudioEndpoint(eCapture, eConsole)?.Activate(CLSCTX_ALL, None) }
}

/// Whether nobody can hear the user. None without a microphone.
pub fn silent() -> Option<bool> {
    unsafe { microphone().ok()?.GetMute().ok().map(|m| m.as_bool()) }
}

pub fn silence(on: bool) -> Result<()> {
    unsafe { microphone()?.SetMute(on, std::ptr::null()) }
}

/// The apps that make sound, or just did, and how loud each is.
pub fn voices() -> Vec<Value> {
    let mut all: Vec<(String, f32, bool)> = vec![];
    let _ = each(|one, volume, exe| unsafe {
        let Ok(state) = one.GetState() else { return };
        if state == AudioSessionStateExpired {
            return;
        }
        let muted = volume.GetMute().is_ok_and(|m| m.as_bool());
        let level = if muted { 0.0 } else { volume.GetMasterVolume().unwrap_or(1.0) };
        let plays = state == AudioSessionStateActive;
        match all.iter_mut().find(|a| a.0.eq_ignore_ascii_case(&exe)) {
            Some(a) => a.2 |= plays,
            None => all.push((exe, level, plays)),
        }
    });
    all.sort_by_key(|a| !a.2);
    all.into_iter().take(8).map(|(exe, level, _)| json!({ "exe": exe, "level": level })).collect()
}

/// Changes how loud all of an app is.
pub fn loud(exe: &str, to: f32) {
    let _ = each(|_, volume, own| unsafe {
        if own.eq_ignore_ascii_case(exe) {
            let _ = volume.SetMasterVolume(to.clamp(0.0, 1.0), std::ptr::null());
            let _ = volume.SetMute(to <= 0.0, std::ptr::null());
        }
    });
}
