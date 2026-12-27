//! Microphones and who listens to them, through the audio sessions.

use super::{Call, Seen, LOOK};
use crate::sources::apps::{exe, stem, Faces};
use crate::sources::{post, Event};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;

/// Looks between two searches for new microphones.
const RENEW: u32 = 20;

type Microphone = (IMMDevice, IAudioSessionManager2);

/// `side` is the icon size in pixels.
pub fn start(side: u32) {
    crate::sources::work("calls", move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let Ok(devices) = (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }) else { return };
        let mut faces = Faces::new(side);
        let mut seen = Seen::default();
        let mut mics = vec![];
        for turn in 0u32.. {
            // Opening the devices is the costly part, so that happens rarely.
            if turn.is_multiple_of(RENEW) {
                mics = microphones(&devices).unwrap_or_default();
            }
            if let Some(change) = seen.look(listeners(&mics)) {
                post(Event::Call(change.map(|path| {
                    let face = faces.get(&path, Some(&path));
                    let pids = running().into_iter().filter(|r| r.1 == path).map(|r| r.0).collect();
                    let since = crate::sources::ai::now() - LOOK.as_secs() as i64;
                    Box::new(Call { name: face.name, icon: face.icon, path, pids, since })
                })));
            }
            std::thread::sleep(LOOK);
        }
    });
}

/// Programs listening to any microphone, without parts of the system.
fn listeners(mics: &[Microphone]) -> Vec<String> {
    let mut found = vec![];
    each(mics, |_, path| {
        if !path.to_lowercase().contains(":\\windows\\") && !found.contains(&path) {
            found.push(path);
        }
    });
    found
}

fn microphones(devices: &IMMDeviceEnumerator) -> Result<Vec<Microphone>> {
    let mut found = vec![];
    unsafe {
        let all = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        for i in 0..all.GetCount()? {
            let device = all.Item(i)?;
            if let Ok(manager) = device.Activate(CLSCTX_ALL, None) {
                found.push((device, manager));
            }
        }
    }
    Ok(found)
}

/// Calls `f` for each program with an open stream from a microphone.
fn each(mics: &[Microphone], mut f: impl FnMut(&IMMDevice, String)) {
    for (device, manager) in mics {
        let Ok(sessions) = (unsafe { manager.GetSessionEnumerator() }) else { continue };
        for i in 0..unsafe { sessions.GetCount() }.unwrap_or(0) {
            let session = unsafe { sessions.GetSession(i) }.and_then(|s| s.cast::<IAudioSessionControl2>());
            let Ok(s) = session else { continue };
            if unsafe { s.GetState() }.is_ok_and(|s| s == AudioSessionStateActive) {
                if let Some(path) = unsafe { s.GetProcessId() }.ok().and_then(exe) {
                    f(device, path);
                }
            }
        }
    }
}

pub fn running() -> Vec<(u32, String)> {
    let mut found = vec![];
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut p).is_ok();
        while more {
            if let Some(path) = exe(p.th32ProcessID) {
                found.push((p.th32ProcessID, path));
            }
            more = Process32NextW(list, &mut p).is_ok();
        }
        let _ = CloseHandle(list);
    }
    found
}

/// The microphones an app listens to.
pub struct Mic {
    devices: Vec<IAudioEndpointVolume>,
    /// Switched off from here, so it must be switched on again.
    ours: bool,
}

impl Mic {
    pub fn of(path: &str) -> Self {
        Self { devices: devices(&stem(path)).unwrap_or_default(), ours: false }
    }

    pub fn found(&self) -> bool {
        !self.devices.is_empty()
    }

    pub fn muted(&self) -> bool {
        self.found() && self.devices.iter().all(|d| unsafe { d.GetMute() }.is_ok_and(|m| m.as_bool()))
    }

    pub fn mute(&mut self, on: bool) {
        for d in &self.devices {
            let _ = unsafe { d.SetMute(on, std::ptr::null()) };
        }
        self.ours = on;
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        // Never leave the microphone off after the call.
        if self.ours {
            self.mute(false);
        }
    }
}

fn devices(program: &str) -> Result<Vec<IAudioEndpointVolume>> {
    let mut found = vec![];
    let all: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    each(&microphones(&all)?, |device, path| {
        if stem(&path) == program {
            found.extend(unsafe { device.Activate(CLSCTX_ALL, None) });
        }
    });
    Ok(found)
}
