//! Core Audio says when the volume or the microphone changes. The rest is looked
//! at, which needs no permission. A Mac has only Caps Lock, and lets no app ask
//! how bright its screen is.

use super::{percent, Of, Reading, Want};
use crate::sources::audio::{self, address, Address, Id, GLOBAL, INPUT, SYSTEM};
use crate::sources::volume::{LEFT, MUTE, VOLUME};
use crate::sources::{post, Event};
use skylight_mac::cf::{self, CFStringRef, CFTypeRef, CGEventSourceFlagsState};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyLocalizedName: CFStringRef;
    fn TISCopyCurrentKeyboardInputSource() -> CFTypeRef;
    fn TISGetInputSourceProperty(source: CFTypeRef, key: CFStringRef) -> CFTypeRef;
}

/// kCGEventSourceStateHIDSystemState and kCGEventFlagMaskAlphaShift.
const KEYBOARD: i32 = 1;
const CAPS: u64 = 1 << 16;

const MIC_MUTE: Address = address(b"mute", INPUT);
/// The output and the input in use.
const IN_USE: [Address; 2] = [address(b"dOut", GLOBAL), address(b"dIn ", GLOBAL)];
const SPEAKER: [Address; 3] = [VOLUME, LEFT, MUTE];

/// Something about the sound changed since the last look.
static HEARD: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn heard(_: Id, _: u32, _: *const Address, _: *mut c_void) -> i32 {
    // One event is enough until somebody has looked.
    if !HEARD.swap(true, Relaxed) {
        post(Event::Switched);
    }
    0
}

/// Whether the system has to be asked, as it does not say by itself.
pub fn asks(want: Want) -> bool {
    want.locks || want.language
}

#[derive(Default)]
pub struct Watch {
    /// What it listens to now.
    ears: Vec<(Id, Address)>,
    want: (bool, bool),
    sound: Of<(u8, bool)>,
    mic: Of<bool>,
}

impl Watch {
    pub fn read(&mut self, want: Want) -> Reading {
        let sound = (want.levels, want.mic);
        if HEARD.swap(false, Relaxed) || sound != self.want {
            self.listen(sound);
        }
        Reading {
            locks: want.locks.then(|| [unsafe { CGEventSourceFlagsState(KEYBOARD) } & CAPS != 0, false, false]),
            mic: self.mic,
            sound: self.sound,
            light: None,
            language: if want.language { language() } else { None },
        }
    }

    /// Listens to the devices in use, and reads how they are.
    fn listen(&mut self, want: (bool, bool)) {
        self.want = want;
        let speaker = audio::default_output().filter(|_| want.0);
        let mic = audio::default_input().filter(|_| want.1);
        let mut ears = vec![];
        if want.0 || want.1 {
            ears.extend(IN_USE.map(|a| (SYSTEM, a)));
        }
        ears.extend(speaker.into_iter().flat_map(|d| SPEAKER.map(|a| (d, a))));
        ears.extend(mic.map(|d| (d, MIC_MUTE)));
        let same = |a: &(Id, Address), b: &(Id, Address)| a.0 == b.0 && a.1.selector == b.1.selector && a.1.scope == b.1.scope && a.1.element == b.1.element;
        for (id, at) in self.ears.iter().filter(|o| !ears.iter().any(|n| same(o, n))) {
            unsafe { audio::AudioObjectRemovePropertyListener(*id, at, heard, std::ptr::null_mut()) };
        }
        for (id, at) in ears.iter().filter(|n| !self.ears.iter().any(|o| same(o, n))) {
            unsafe { audio::AudioObjectAddPropertyListener(*id, at, heard, std::ptr::null_mut()) };
        }
        self.ears = ears;
        self.sound = speaker.and_then(|d| {
            let level = audio::get::<f32>(d, VOLUME).or_else(|| audio::get(d, LEFT))?;
            Some((d as u64, (percent(level), audio::get::<u32>(d, MUTE).is_some_and(|m| m != 0))))
        });
        self.mic = mic.and_then(|d| Some((d as u64, audio::get::<u32>(d, MIC_MUTE)? != 0)));
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.listen((false, false));
    }
}

/// The input source, by the name in the menu bar. It is the same for all windows.
fn language() -> Of<(String, String)> {
    unsafe {
        let source = cf::Owned::new(TISCopyCurrentKeyboardInputSource())?;
        // Belongs to the source.
        let name = cf::read_string(TISGetInputSourceProperty(source.0, kTISPropertyLocalizedName))?;
        Some((0, (name, String::new())))
    }
}
