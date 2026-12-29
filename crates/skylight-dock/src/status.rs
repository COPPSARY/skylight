//! Clock, battery, sound, network, input language and microphone. Windows tells
//! when one of them changes, so nothing here is asked again and again.

use crate::event::{post, Event};
use std::cell::RefCell;
use windows::core::{implement, w, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Net {
    #[default]
    None,
    Wire,
    Wireless,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub time: String,
    pub date: String,
    /// Three letters for what is typed, such as ENG.
    pub language: String,
    /// In percent, and whether it charges. None without a battery.
    pub battery: Option<(u8, bool)>,
    /// In percent, or None while muted.
    pub sound: Option<u8>,
    pub net: Net,
    /// An app listens.
    pub mic: bool,
}

/// The signs that Windows itself uses, from its icon font.
impl Status {
    pub fn net_sign(&self) -> char {
        match self.net { Net::None => '\u{f384}', Net::Wire => '\u{e839}', Net::Wireless => '\u{e701}' }
    }
    pub fn sound_sign(&self) -> char {
        match self.sound { None => '\u{e74f}', Some(0) => '\u{e992}', Some(1..=33) => '\u{e993}', Some(34..=66) => '\u{e994}', _ => '\u{e995}' }
    }
    pub fn battery_sign(&self) -> Option<char> {
        let (left, plugged) = self.battery?;
        char::from_u32(if plugged { 0xebab } else { 0xeba0 } + (left as u32 + 5).min(100) / 10)
    }
}

thread_local! {
    static SOUND: RefCell<Option<Sound>> = const { RefCell::new(None) };
}

pub fn read() -> Status {
    let mut power = SYSTEM_POWER_STATUS::default();
    let known = unsafe { GetSystemPowerStatus(&mut power) }.is_ok();
    // 128 says that there is no battery, and 255 that nobody knows.
    let battery = (known && power.BatteryFlag & 128 == 0 && power.BatteryLifePercent <= 100)
        .then_some((power.BatteryLifePercent, power.ACLineStatus == 1));
    Status { time: time(), date: date(), language: crate::tongue::short(crate::tongue::now()), battery, sound: sound(), net: net(), mic: mic() }
}

fn time() -> String {
    let mut text = [0u16; 80];
    let len = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut text)) };
    String::from_utf16_lossy(&text[..(len as usize).saturating_sub(1)])
}

fn date() -> String {
    let mut text = [0u16; 80];
    let len = unsafe { GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, None, PCWSTR::null(), Some(&mut text), PCWSTR::null()) };
    String::from_utf16_lossy(&text[..(len as usize).saturating_sub(1)])
}

fn net() -> Net {
    unsafe {
        // The way to the internet, by any address out there. Nothing is sent.
        let mut way = 0;
        if GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut way) != 0 {
            return Net::None;
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: way, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() || row.OperStatus != IfOperStatusUp {
            return Net::None;
        }
        if row.Type == IF_TYPE_IEEE80211 { Net::Wireless } else { Net::Wire }
    }
}

const LISTENERS: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";

/// Windows notes when each app began and stopped to use the microphone.
fn mic() -> bool {
    [LISTENERS.to_string(), format!("{LISTENERS}\\NonPackaged")].iter().any(|place| unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(place.as_str()), None, KEY_READ, &mut key).is_err() {
            return false;
        }
        let mut name = [0u16; 512];
        let mut on = false;
        for i in 0.. {
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            let number = |what| {
                let (mut v, mut size) = (u64::MAX, 8);
                let read = RegGetValueW(key, PCWSTR(name.as_ptr()), what, RRF_RT_REG_QWORD, None, Some((&raw mut v).cast()), Some(&mut size));
                read.is_ok().then_some(v)
            };
            if number(w!("LastUsedTimeStop")) == Some(0) && number(w!("LastUsedTimeStart")).is_some_and(|v| v > 0) {
                on = true;
                break;
            }
        }
        let _ = RegCloseKey(key);
        on
    })
}

struct Sound {
    level: IAudioEndpointVolume,
    ear: IAudioEndpointVolumeCallback,
}

impl Drop for Sound {
    fn drop(&mut self) {
        let _ = unsafe { self.level.UnregisterControlChangeNotify(&self.ear) };
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct Ear;

impl IAudioEndpointVolumeCallback_Impl for Ear_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        post(Event::Status);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct Plugs;

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for Plugs_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eConsole {
            post(Event::Speaker);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

fn sound() -> Option<u8> {
    SOUND.with_borrow(|s| {
        let level = &s.as_ref()?.level;
        unsafe {
            (!level.GetMute().ok()?.as_bool()).then_some((level.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u8)
        }
    })
}

/// How loud it is from 0 to 1, and whether it is muted.
pub fn volume() -> Option<(f32, bool)> {
    SOUND.with_borrow(|s| {
        let level = &s.as_ref()?.level;
        unsafe { Some((level.GetMasterVolumeLevelScalar().ok()?, level.GetMute().ok()?.as_bool())) }
    })
}

pub fn set_volume(to: f32) {
    SOUND.with_borrow(|s| {
        let Some(s) = s else { return };
        unsafe {
            let _ = s.level.SetMasterVolumeLevelScalar(to.clamp(0.0, 1.0), std::ptr::null());
            if to > 0.0 {
                let _ = s.level.SetMute(false, std::ptr::null());
            }
        }
    });
}

pub fn mute(on: bool) {
    SOUND.with_borrow(|s| s.as_ref().map(|s| unsafe { s.level.SetMute(on, std::ptr::null()) }));
}

/// Until the battery is empty, in minutes, once Windows has worked it out.
pub fn left() -> Option<u32> {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.ok()?;
    (power.BatteryLifeTime != u32::MAX && power.ACLineStatus == 0).then_some(power.BatteryLifeTime / 60)
}

/// Follows the speakers in use now.
pub fn hear() {
    let open = || unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let one = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let level: IAudioEndpointVolume = one.Activate(CLSCTX_ALL, None)?;
        let ear: IAudioEndpointVolumeCallback = Ear.into();
        level.RegisterControlChangeNotify(&ear)?;
        windows::core::Result::Ok(Sound { level, ear })
    };
    SOUND.set(open().ok());
}

/// Starts to listen for changes. The clock has a timer, and the battery a message.
pub fn start() {
    hear();
    unsafe {
        let plugs = || -> Result<()> {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            // Both stay until the program ends. Windows does not keep who listens.
            let ear = std::mem::ManuallyDrop::new(IMMNotificationClient::from(Plugs));
            all.RegisterEndpointNotificationCallback(&*ear)?;
            std::mem::forget(all);
            Ok(())
        };
        let _ = plugs();
        let mut handle = HANDLE::default();
        let _ = NotifyIpInterfaceChange(Default::default(), Some(moved), None, 0, &mut handle);
    }
    let _ = std::thread::Builder::new().name("mic".into()).stack_size(64 << 10).spawn(|| unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(LISTENERS), None, KEY_NOTIFY, &mut key).is_err() {
            return;
        }
        while RegNotifyChangeKeyValue(key, true, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, None, false).is_ok() {
            post(Event::Status);
        }
    });
}

unsafe extern "system" fn moved(_: *const core::ffi::c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
    post(Event::Status);
}

/// Changes the sound by some percent, as a wheel over it does.
pub fn louder(by: f32) {
    SOUND.with_borrow(|s| {
        let Some(s) = s else { return };
        unsafe {
            let Ok(now) = s.level.GetMasterVolumeLevelScalar() else { return };
            let _ = s.level.SetMasterVolumeLevelScalar((now + by / 100.0).clamp(0.0, 1.0), std::ptr::null());
            if by > 0.0 {
                let _ = s.level.SetMute(false, std::ptr::null());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_has_a_time_and_a_language() {
        let s = read();
        println!("{s:?}");
        assert!(!s.time.is_empty() && !s.date.is_empty());
    }

    /// Windows does not keep what it is given here. Whoever hears of other speakers
    /// has to keep it, or Windows calls something that is gone.
    #[test]
    fn windows_does_not_keep_who_listens() {
        use windows::core::Interface;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let one = IMMNotificationClient::from(Plugs);
            let count = || {
                let base = &one.vtable().base__;
                (base.AddRef)(one.as_raw());
                (base.Release)(one.as_raw())
            };
            let before = count();
            all.RegisterEndpointNotificationCallback(&one).unwrap();
            println!("held {before} times before and {} after", count());
            assert_eq!(count(), before);
            all.UnregisterEndpointNotificationCallback(&one).unwrap();
        }
    }

    #[test]
    fn signs_follow_the_levels() {
        let mut s = Status { battery: Some((100, false)), sound: Some(40), ..Default::default() };
        assert_eq!((s.battery_sign(), s.sound_sign()), (Some('\u{ebaa}'), '\u{e994}'));
        s.battery = Some((3, true));
        s.sound = None;
        assert_eq!((s.battery_sign(), s.sound_sign()), (Some('\u{ebab}'), '\u{e74f}'));
        s.battery = None;
        assert_eq!(s.battery_sign(), None);
    }
}
