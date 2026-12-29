//! What sends and receives: Wi-Fi, Bluetooth, and airplane mode for all of them.

use serde_json::{json, Value};
use windows::core::{interface, Interface, Result, GUID, HRESULT, HSTRING};
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Foundation::IPropertyValue;
use windows::Win32::System::Com::*;

pub const WIFI: RadioKind = RadioKind::WiFi;
pub const BLUE: RadioKind = RadioKind::Bluetooth;

/// Whether Wi-Fi and Bluetooth are on. None for what is not there.
pub fn state() -> (Option<bool>, Option<bool>) {
    let all = all().unwrap_or_default();
    let of = |kind| all.iter().find(|r| r.Kind().is_ok_and(|k| k == kind)).and_then(|r| Some(r.State().ok()? == RadioState::On));
    (of(WIFI), of(BLUE))
}

fn all() -> Result<Vec<Radio>> {
    Ok(Radio::GetRadiosAsync()?.join()?.into_iter().collect())
}

pub fn set(kind: RadioKind, on: bool) -> Result<()> {
    Radio::RequestAccessAsync()?.join()?;
    for r in all()?.iter().filter(|r| r.Kind().is_ok_and(|k| k == kind)) {
        let done = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()?;
        if done != RadioAccessStatus::Allowed {
            return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
        }
    }
    Ok(())
}

/// What Windows' own switch for airplane mode uses. It is not described anywhere.
const RADIOS: GUID = GUID::from_u128(0x581333f6_28db_41be_bc7a_ff201f12f3f6);

#[interface("db3afbfb-08e6-46c6-aa70-bf9a34c30ab7")]
unsafe trait IRadios: windows::core::IUnknown {
    unsafe fn supported(&self, to: *mut u32) -> HRESULT;
    unsafe fn instances(&self, to: *mut *mut core::ffi::c_void) -> HRESULT;
    unsafe fn read(&self, on: *mut i32, own: *mut i32, why: *mut i32) -> HRESULT;
    unsafe fn write(&self, on: i32) -> HRESULT;
}

fn radios() -> Result<IRadios> {
    unsafe { CoCreateInstance(&RADIOS, None, CLSCTX_ALL) }
}

pub fn flying() -> Option<bool> {
    let (mut on, mut own, mut why) = (1, 0, 0);
    unsafe { radios().ok()?.read(&mut on, &mut own, &mut why) }.ok().ok()?;
    Some(on == 0)
}

pub fn fly(on: bool) -> Result<()> {
    unsafe { radios()?.write(!on as i32) }.ok()
}

const CONNECTED: &str = "System.Devices.Aep.IsConnected";

/// The devices that were paired, those in use first.
pub fn near() -> Vec<Value> {
    let read = |which: Result<HSTRING>| -> Result<Vec<(String, bool)>> {
        let wanted: windows::Foundation::Collections::IIterable<HSTRING> = vec![HSTRING::from(CONNECTED)].into();
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&which?, &wanted)?.join()?;
        Ok(all.into_iter().filter_map(|d| {
            let on = d.Properties().and_then(|p| p.Lookup(&CONNECTED.into())).and_then(|v| v.cast::<IPropertyValue>()).and_then(|v| v.GetBoolean());
            Some((d.Name().ok()?.to_string_lossy(), on.unwrap_or(false)))
        }).collect())
    };
    let mut all = read(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default();
    // Many are there twice, once for each kind of Bluetooth.
    for (name, on) in read(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default() {
        match all.iter_mut().find(|a| a.0 == name) {
            Some(a) => a.1 |= on,
            None => all.push((name, on)),
        }
    }
    all.retain(|a| !a.0.is_empty());
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    all.into_iter().map(|(name, on)| json!({ "name": name, "on": on })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sets Bluetooth to what it is already, so nothing happens but the asking.
    #[test]
    #[ignore]
    fn windows_lets_it_switch() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let Some(now) = state().1 else { return };
        set(BLUE, now).unwrap();
        assert_eq!(state().1, Some(now));
    }
}
