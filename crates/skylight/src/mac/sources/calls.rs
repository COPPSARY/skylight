//! The Mac side of noticing calls: who records from a microphone, and muting.

use super::{Call, Seen, LOOK};
use crate::sources::apps::{exe, Faces};
use crate::sources::audio::{self, address, Address, Id, INPUT};
use crate::sources::{post, Event};

/// `side` is the icon size in points.
pub fn start(side: u32) {
    let side = (side as f64 * skylight_mac::host::backing()) as u32;
    crate::sources::work("calls", move || {
        let mut faces = Faces::new(side);
        let mut seen = Seen::default();
        loop {
            objc2::rc::autoreleasepool(|_| {
                if let Some(change) = seen.look(listeners()) {
                    post(Event::Call(change.map(|path| {
                        let face = faces.get(&path, Some(&path));
                        let pids = running().into_iter().filter(|r| r.1 == path).map(|r| r.0).collect();
                        let since = crate::sources::ai::now() - LOOK.as_secs() as i64;
                        Box::new(Call { name: face.name, icon: face.icon, path, pids, since })
                    })));
                }
            });
            std::thread::sleep(LOOK);
        }
    });
}

/// The app a program belongs to: the outermost bundle around it, so that
/// helpers count as the app they help.
pub fn app_of(path: &str) -> String {
    match path.find(".app/") {
        Some(at) => path[..at + 4].into(),
        None => path.into(),
    }
}

/// Parts of the system that listen for their own reasons, such as Siri.
fn system(path: &str) -> bool {
    ["/System/", "/usr/", "/Library/Apple/"].iter().any(|p| path.starts_with(p))
        // Apps of the system that make calls are apps all the same.
        && !path.starts_with("/System/Applications/")
}

fn listeners() -> Vec<String> {
    let mut found = vec![];
    for p in audio::processes().into_iter().filter(|p| p.listening && p.pid != std::process::id()) {
        let Some(path) = exe(p.pid).filter(|p| !system(p)) else { continue };
        let app = app_of(&path);
        if !found.contains(&app) {
            found.push(app);
        }
    }
    found
}

pub fn running() -> Vec<(u32, String)> {
    unsafe extern "C" {
        fn proc_listallpids(buffer: *mut i32, size: i32) -> i32;
    }
    let mut pids = vec![0i32; 8192];
    let count = unsafe { proc_listallpids(pids.as_mut_ptr(), (pids.len() * 4) as i32) };
    pids.truncate(count.max(0) as usize);
    pids.into_iter().filter_map(|p| Some((p as u32, app_of(&exe(p as u32)?)))).collect()
}

const MUTE: Address = address(b"mute", INPUT);
const LEVEL: Address = address(b"vmvc", INPUT);

/// The microphone an app listens to. Macs cannot mute it for one app only, so
/// this mutes the microphone itself.
pub struct Mic {
    device: Option<Id>,
    /// Switched off from here, so it must be switched on again.
    ours: bool,
    /// Level to go back to on a device that has no mute switch.
    before: f32,
}

impl Mic {
    pub fn of(_: &str) -> Self {
        let device = audio::default_input().filter(|d| audio::settable(*d, MUTE) || audio::settable(*d, LEVEL));
        Self { device, ours: false, before: 1.0 }
    }

    pub fn found(&self) -> bool {
        self.device.is_some()
    }

    pub fn muted(&self) -> bool {
        let Some(device) = self.device else { return false };
        if audio::settable(device, MUTE) {
            audio::get::<u32>(device, MUTE).is_some_and(|m| m != 0)
        } else {
            audio::get::<f32>(device, LEVEL).is_some_and(|v| v <= 0.0)
        }
    }

    pub fn mute(&mut self, on: bool) {
        let Some(device) = self.device else { return };
        if audio::settable(device, MUTE) {
            audio::set(device, MUTE, on as u32);
        } else if on {
            self.before = audio::get::<f32>(device, LEVEL).filter(|v| *v > 0.0).unwrap_or(1.0);
            audio::set(device, LEVEL, 0.0f32);
        } else {
            audio::set(device, LEVEL, self.before);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_count_as_their_app() {
        assert_eq!(app_of("/Applications/Chat.app/Contents/Frameworks/Chat Helper.app/Contents/MacOS/x"), "/Applications/Chat.app");
        assert_eq!(app_of("/usr/local/bin/tool"), "/usr/local/bin/tool");
        assert!(system("/System/Library/CoreServices/Siri.app/Contents/MacOS/Siri"));
        assert!(!system("/System/Applications/FaceTime.app"));
        assert!(!system("/Applications/Chat.app"));
        assert!(running().iter().any(|r| r.0 == std::process::id()));
    }
}
