//! Windows says when the volume, the microphone or the brightness changes. The
//! rest is looked at. A hook would see every key, so there is none.
#![allow(non_snake_case)] // COM method names

use super::{percent, Of, Reading, Want};
use crate::sources::{post, Event};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use windows::core::{implement, w, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, PROPERTYKEY};
use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SNATIVELANGUAGENAME};
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::POWERBROADCAST_SETTING;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemServices::GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A volume changed, or another device is in use now.
static HEARD: AtomicBool = AtomicBool::new(false);
static MOVED: AtomicBool = AtomicBool::new(false);
/// Brightness in percent, or more than that if it was never told.
static LIGHT: AtomicU8 = AtomicU8::new(u8::MAX);

/// Whether Windows has to be asked, as it does not say by itself.
pub fn asks(want: Want) -> bool {
    want.locks || want.language
}

/// One event is enough until somebody has looked.
fn tell(what: &AtomicBool) {
    if !what.swap(true, Relaxed) {
        post(Event::Switched);
    }
}

/// Whether a `WM_POWERBROADCAST` with `PBT_POWERSETTINGCHANGE` is about the
/// brightness, which is kept then.
///
/// # Safety
/// `news` has to be what came with that message.
pub unsafe fn lit(news: LPARAM) -> bool {
    let Some(news) = (unsafe { (news.0 as *const POWERBROADCAST_SETTING).as_ref() }) else { return false };
    let ours = news.PowerSetting == GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS;
    if ours {
        LIGHT.store(news.Data[0], Relaxed);
    }
    ours
}

#[implement(IAudioEndpointVolumeCallback)]
struct Heard;
impl IAudioEndpointVolumeCallback_Impl for Heard_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        tell(&HEARD);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct Moved;
impl IMMNotificationClient_Impl for Moved_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if role == eConsole {
            tell(&MOVED);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// The speaker or the microphone in use.
struct End {
    level: IAudioEndpointVolume,
    now: (u8, bool),
}

impl End {
    fn look(&mut self) {
        unsafe {
            let level = self.level.GetMasterVolumeLevelScalar().map_or(self.now.0, percent);
            self.now = (level, self.level.GetMute().map_or(self.now.1, |m| m.as_bool()));
        }
    }
}

/// What tells about the sound devices.
struct Ears {
    devices: IMMDeviceEnumerator,
    heard: IAudioEndpointVolumeCallback,
    moved: IMMNotificationClient,
    /// For which of the two it listens now.
    want: (bool, bool),
    speaker: Option<End>,
    mic: Option<End>,
    /// Counts the times other devices were taken.
    turn: u64,
}

impl Ears {
    fn new() -> Result<Self> {
        let devices: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let moved: IMMNotificationClient = Moved.into();
        unsafe { devices.RegisterEndpointNotificationCallback(&moved)? };
        Ok(Self { devices, heard: Heard.into(), moved, want: (false, false), speaker: None, mic: None, turn: 0 })
    }

    fn take(&self, which: EDataFlow) -> Option<End> {
        unsafe {
            let device = self.devices.GetDefaultAudioEndpoint(which, eConsole).ok()?;
            let level: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            level.RegisterControlChangeNotify(&self.heard).ok()?;
            let mut end = End { level, now: (0, false) };
            end.look();
            Some(end)
        }
    }

    fn leave(&mut self) {
        for end in [self.speaker.take(), self.mic.take()].into_iter().flatten() {
            let _ = unsafe { end.level.UnregisterControlChangeNotify(&self.heard) };
        }
    }

    fn look(&mut self, want: (bool, bool)) {
        // Both are cleared before anything is read, so nothing is missed.
        let (moved, heard) = (MOVED.swap(false, Relaxed), HEARD.swap(false, Relaxed));
        if moved || want != self.want {
            self.leave();
            self.want = want;
            self.turn += 1;
            self.speaker = want.0.then(|| self.take(eRender)).flatten();
            self.mic = want.1.then(|| self.take(eCapture)).flatten();
        } else if heard {
            self.speaker.iter_mut().chain(&mut self.mic).for_each(End::look);
        }
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        self.leave();
        let _ = unsafe { self.devices.UnregisterEndpointNotificationCallback(&self.moved) };
    }
}

#[derive(Default)]
pub struct Watch {
    ears: Option<Ears>,
    /// The layout last seen, with its names.
    layout: Option<(usize, (String, String))>,
}

impl Watch {
    pub fn read(&mut self, want: Want) -> Reading {
        let sound = (want.levels, want.mic);
        if sound == (false, false) {
            self.ears = None;
        } else {
            if self.ears.is_none() {
                self.ears = Ears::new().ok();
            }
            if let Some(ears) = &mut self.ears {
                ears.look(sound);
            }
        }
        let ears = self.ears.as_ref();
        let light = LIGHT.load(Relaxed);
        Reading {
            locks: want.locks.then(locks),
            mic: ears.and_then(|e| Some((e.turn, e.mic.as_ref()?.now.1))),
            sound: ears.and_then(|e| Some((e.turn, e.speaker.as_ref()?.now))),
            light: (want.levels && light <= 100).then_some(light),
            language: if want.language { self.language() } else { None },
        }
    }

    fn language(&mut self) -> Of<(String, String)> {
        let (window, layout) = layout()?;
        if self.layout.as_ref().is_none_or(|l| l.0 != layout) {
            self.layout = Some((layout, names(layout)));
        }
        Some((window, self.layout.as_ref()?.1.clone()))
    }
}

fn locks() -> [bool; 3] {
    // The lowest bit is whether it is on, the highest whether it is held.
    [VK_CAPITAL, VK_NUMLOCK, VK_SCROLL].map(|k| unsafe { GetKeyState(k.0 as i32) } & 1 != 0)
}

/// The keyboard layout where the user types, and the window if each has its own.
fn layout() -> Option<(u64, usize)> {
    unsafe {
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(0, &mut info).ok()?;
        let window = if info.hwndFocus.is_invalid() { info.hwndActive } else { info.hwndFocus };
        let mut class = [0u16; 32];
        let long = GetClassNameW(window, &mut class) as usize;
        // An old console does not tell which one it uses.
        if window.is_invalid() || String::from_utf16_lossy(&class[..long]) == "ConsoleWindowClass" {
            return None;
        }
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(window, None)).0 as usize;
        let mut each = 0u32;
        let _ = SystemParametersInfoW(SPI_GETTHREADLOCALINPUTSETTINGS, 0, Some((&raw mut each).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        (layout != 0).then_some((if each != 0 { window.0 as u64 } else { 0 }, layout))
    }
}

/// What a layout is for, and its own name if the language has several.
fn names(layout: usize) -> (String, String) {
    let language = |l: usize| l as u32 & 0xffff;
    let mut name = [0u16; 96];
    let long = unsafe { GetLocaleInfoW(language(layout), LOCALE_SNATIVELANGUAGENAME, Some(&mut name)) };
    let name = String::from_utf16_lossy(&name[..(long.max(1) - 1) as usize]);
    let mut all = [HKL::default(); 32];
    let count = unsafe { GetKeyboardLayoutList(Some(&mut all)) }.max(0) as usize;
    let several = all[..count.min(all.len())].iter().filter(|l| language(l.0 as usize) == language(layout)).count() > 1;
    (name, if several { title(layout).unwrap_or_default() } else { String::new() })
}

const LAYOUTS: PCWSTR = w!("SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts");

/// What Windows calls a layout. The upper half says which one it is, either by
/// the language it was made for or by a number of its own.
fn title(layout: usize) -> Option<String> {
    let which = (layout >> 16) as u32 & 0xffff;
    if which & 0xf000 != 0xf000 {
        return text(&format!("{which:08x}"), w!("Layout Text"));
    }
    let own = |key: &String| text(key, w!("Layout Id")).and_then(|id| u32::from_str_radix(&id, 16).ok()) == Some(which & 0xfff);
    text(&keys().into_iter().find(own)?, w!("Layout Text"))
}

fn text(key: &str, value: PCWSTR) -> Option<String> {
    let path = HSTRING::from(format!("{}\\{key}", unsafe { LAYOUTS.to_string() }.ok()?));
    let mut out = [0u16; 128];
    let mut size = size_of_val(&out) as u32;
    let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &path, value, RRF_RT_REG_SZ, None, Some(out.as_mut_ptr().cast()), Some(&mut size)) };
    (read == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&out[..(size as usize / 2).saturating_sub(1)]))
}

/// Every layout Windows knows.
fn keys() -> Vec<String> {
    let mut found = vec![];
    unsafe {
        let mut all = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, LAYOUTS, None, KEY_READ, &mut all) != ERROR_SUCCESS {
            return found;
        }
        for i in 0.. {
            let mut name = [0u16; 32];
            let mut long = name.len() as u32;
            if RegEnumKeyExW(all, i, Some(PWSTR(name.as_mut_ptr())), &mut long, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            found.push(String::from_utf16_lossy(&name[..long as usize]));
        }
        let _ = RegCloseKey(all);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes the volume and mutes the microphone for a moment, so it only runs
    /// when asked for.
    #[test]
    #[ignore]
    fn hears_the_volume_and_the_microphone() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let wait = || std::thread::sleep(std::time::Duration::from_millis(300));
        let mut watch = Watch::default();
        let want = Want { locks: true, mic: true, language: true, levels: true };
        let before = watch.read(want);
        println!("{before:?}, layout {:x?}", watch.layout);
        let all = Ears::new().unwrap();
        let (speaker, mic) = (all.take(eRender), all.take(eCapture));
        if let Some(end) = &speaker {
            let (level, to) = (unsafe { end.level.GetMasterVolumeLevelScalar() }.unwrap(), if end.now.0 > 50 { -0.05 } else { 0.05 });
            unsafe { end.level.SetMasterVolumeLevelScalar(level + to, std::ptr::null()) }.unwrap();
            wait();
            let after = watch.read(want).sound;
            unsafe { end.level.SetMasterVolumeLevelScalar(level, std::ptr::null()) }.unwrap();
            assert!(after.is_some() && after != before.sound, "{after:?}");
        }
        if let Some(end) = &mic {
            unsafe { end.level.SetMute(!end.now.1, std::ptr::null()) }.unwrap();
            wait();
            let after = watch.read(want).mic;
            unsafe { end.level.SetMute(end.now.1, std::ptr::null()) }.unwrap();
            assert_eq!(after.map(|m| m.1), Some(!end.now.1));
        }
        wait();
        assert_eq!((watch.read(want).sound, watch.read(want).mic), (before.sound, before.mic));
    }

    #[test]
    fn layouts_have_names() {
        // English, with the usual keys and with Dvorak.
        assert_eq!(title(0x0409_0409).as_deref(), Some("US"));
        assert_eq!(title(0xf002_0409).as_deref(), Some("United States-Dvorak"));
        assert_eq!(title(0xffff_0409), None);
        assert!(names(0x0409_0409).0.starts_with("English"));
    }
}
