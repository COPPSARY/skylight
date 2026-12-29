//! Which apps make sound, and how loud each one is. Windows tells when that changes,
//! so nothing is asked again and again. It only tells a thread of the right kind, so
//! all of this has one of its own, which sleeps in between.

use crate::desk;
use crate::event::{post, Event};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{implement, Interface, Ref, Result, BOOL, GUID, PCWSTR};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Several things change at once when an app begins to play.
const SETTLE: Duration = Duration::from_millis(60);

/// One app, by its program. It may be heard several times at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Voice {
    pub exe: String,
    pub pids: Vec<u32>,
    /// It makes sound right now.
    pub on: bool,
    pub level: f32,
    pub muted: bool,
}

enum Wish {
    Look,
    /// Sound comes out of something else.
    Moved,
    Level(String, f32),
    Mute(String, bool),
    End,
}

static TO: Mutex<Option<Sender<Wish>>> = Mutex::new(None);

fn wish(what: Wish) {
    if let Some(to) = &*TO.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = to.send(what);
    }
}

pub fn moved() {
    wish(Wish::Moved);
}

pub fn level(exe: &str, to: f32) {
    wish(Wish::Level(exe.into(), to));
}

pub fn mute(exe: &str, on: bool) {
    wish(Wish::Mute(exe.into(), on));
}

/// Starts or stops listening.
pub fn watch(on: bool) {
    let mut to = TO.lock().unwrap_or_else(|e| e.into_inner());
    if on == to.is_some() {
        return;
    }
    if let Some(old) = to.take() {
        let _ = old.send(Wish::End);
        return;
    }
    let (send, wishes) = channel();
    let own = send.clone();
    if std::thread::Builder::new().name("voices".into()).stack_size(128 << 10).spawn(move || run(own, wishes)).is_ok() {
        *to = Some(send);
    }
}

#[implement(IAudioSessionNotification)]
struct Door(Sender<Wish>);

impl IAudioSessionNotification_Impl for Door_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        let _ = self.0.send(Wish::Look);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct Ear(Sender<Wish>);

#[allow(non_snake_case)]
impl IAudioSessionEvents_Impl for Ear_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        let _ = self.0.send(Wish::Look);
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        let _ = self.0.send(Wish::Look);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        let _ = self.0.send(Wish::Look);
        Ok(())
    }
}

/// Something that sound comes from, for as long as it is listened to.
struct Session {
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    ear: IAudioSessionEvents,
    id: String,
    exe: String,
    pid: u32,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = unsafe { self.control.UnregisterAudioSessionNotification(&self.ear) };
    }
}

struct Room {
    manager: IAudioSessionManager2,
    door: IAudioSessionNotification,
    all: Vec<Session>,
    send: Sender<Wish>,
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = unsafe { self.manager.UnregisterSessionNotification(&self.door) };
    }
}

impl Room {
    fn open(send: &Sender<Wish>) -> Result<Self> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let manager: IAudioSessionManager2 = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
            let door: IAudioSessionNotification = Door(send.clone()).into();
            manager.RegisterSessionNotification(&door)?;
            Ok(Self { manager, door, all: vec![], send: send.clone() })
        }
    }

    /// Listens to those that are new, and forgets those that are over.
    fn look(&mut self) -> Result<Vec<Voice>> {
        let mut old = std::mem::take(&mut self.all);
        unsafe {
            let all = self.manager.GetSessionEnumerator()?;
            for i in 0..all.GetCount()? {
                let Ok(control) = all.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                if control.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                    continue;
                }
                let Ok(text) = control.GetSessionInstanceIdentifier() else { continue };
                let id = text.to_string().unwrap_or_default();
                CoTaskMemFree(Some(text.0.cast()));
                if let Some(at) = old.iter().position(|o| o.id == id) {
                    self.all.push(old.swap_remove(at));
                    continue;
                }
                // Number 0 is for the sounds of Windows itself.
                let Some(pid) = control.GetProcessId().ok().filter(|p| *p != 0) else { continue };
                let (Some(exe), Ok(volume)) = (desk::exe(pid), control.cast()) else { continue };
                let ear: IAudioSessionEvents = Ear(self.send.clone()).into();
                if control.RegisterAudioSessionNotification(&ear).is_ok() {
                    self.all.push(Session { control, volume, ear, id, exe, pid });
                }
            }
        }
        Ok(gather(self.all.iter().map(|s| unsafe {
            Voice {
                exe: s.exe.clone(), pids: vec![s.pid],
                on: s.control.GetState().is_ok_and(|s| s == AudioSessionStateActive),
                level: s.volume.GetMasterVolume().unwrap_or(1.0), muted: s.volume.GetMute().is_ok_and(|m| m.as_bool()),
            }
        })))
    }

    fn each(&self, exe: &str, f: impl Fn(&ISimpleAudioVolume) -> Result<()>) {
        // While trying the dock out, only the program that is there for it is changed.
        let only = std::env::var("DOCK_SEES").ok().filter(|_| cfg!(debug_assertions)).map(|p| p.parse().unwrap_or(0));
        self.all.iter().filter(|s| s.exe.eq_ignore_ascii_case(exe) && only.is_none_or(|p: u32| p == s.pid)).for_each(|s| drop(f(&s.volume)));
    }
}

/// Puts together what belongs to the same app. What is heard says how loud it is.
fn gather(all: impl Iterator<Item = Voice>) -> Vec<Voice> {
    let mut to: Vec<Voice> = vec![];
    for v in all {
        match to.iter_mut().find(|t| t.exe.eq_ignore_ascii_case(&v.exe)) {
            Some(t) => {
                t.pids.extend(v.pids);
                if v.on && !t.on {
                    (t.on, t.level, t.muted) = (true, v.level, v.muted);
                }
            }
            None => to.push(v),
        }
    }
    to
}

fn run(send: Sender<Wish>, wishes: Receiver<Wish>) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut room = Room::open(&send).ok();
    let mut last = vec![];
    let _ = send.send(Wish::Look);
    while let Ok(first) = wishes.recv() {
        // Not for a turn of the wheel, which should be heard at once.
        if matches!(first, Wish::Look | Wish::Moved) {
            std::thread::sleep(SETTLE);
        }
        for what in std::iter::once(first).chain(wishes.try_iter()) {
            match (what, &room) {
                (Wish::End, _) => {
                    drop(room);
                    post(Event::Voices(vec![]));
                    unsafe { CoUninitialize() };
                    return;
                }
                (Wish::Moved, _) => {
                    // The old one goes first, as both would listen to the same.
                    drop(room.take());
                    room = Room::open(&send).ok();
                }
                (Wish::Level(exe, to), Some(r)) => r.each(&exe, |v| unsafe {
                    v.SetMasterVolume(to.clamp(0.0, 1.0), std::ptr::null())?;
                    if to > 0.0 { v.SetMute(false, std::ptr::null()) } else { Ok(()) }
                }),
                (Wish::Mute(exe, on), Some(r)) => r.each(&exe, |v| unsafe { v.SetMute(on, std::ptr::null()) }),
                _ => {}
            }
        }
        let now = room.as_mut().and_then(|r| r.look().ok()).unwrap_or_default();
        if now != last {
            last.clone_from(&now);
            post(Event::Voices(now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_is_heard_twice_is_one() {
        let v = |exe: &str, pid, on, level| Voice { exe: exe.into(), pids: vec![pid], on, level, muted: false };
        let all = gather([v("C:\\a.exe", 1, false, 1.0), v("c:\\A.exe", 2, true, 0.4), v("b.exe", 3, false, 0.7)].into_iter());
        assert_eq!(all, [Voice { pids: vec![1, 2], ..v("C:\\a.exe", 1, true, 0.4) }, v("b.exe", 3, false, 0.7)]);
    }

    /// Only listens. What it prints depends on the computer.
    #[test]
    fn windows_tells_who_is_heard() {
        std::thread::spawn(|| {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let (send, _get) = channel();
            let Ok(mut room) = Room::open(&send) else { return };
            let (first, again) = (room.look().unwrap(), room.look().unwrap());
            println!("{} apps, {} heard now", first.len(), first.iter().filter(|v| v.on).count());
            assert_eq!(first.len(), again.len());
        }).join().unwrap();
    }
}
