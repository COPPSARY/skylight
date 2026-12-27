//! The parts of Core Audio that volume, calls and the meter use.

use skylight_mac::cf::{self, CFStringRef};
use std::ffi::c_void;

pub type Id = u32;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Address {
    pub selector: u32,
    pub scope: u32,
    pub element: u32,
}

pub const fn four(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

pub const SYSTEM: Id = 1;
pub const GLOBAL: u32 = four(b"glob");
pub const OUTPUT: u32 = four(b"outp");
pub const INPUT: u32 = four(b"inpt");

pub const fn address(selector: &[u8; 4], scope: u32) -> Address {
    Address { selector: four(selector), scope, element: 0 }
}

pub type Listener = unsafe extern "C" fn(Id, u32, *const Address, *mut c_void) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    pub fn AudioObjectHasProperty(id: Id, address: *const Address) -> u8;
    pub fn AudioObjectIsPropertySettable(id: Id, address: *const Address, out: *mut u8) -> i32;
    pub fn AudioObjectGetPropertyDataSize(id: Id, address: *const Address, q: u32, qd: *const c_void, size: *mut u32) -> i32;
    pub fn AudioObjectGetPropertyData(
        id: Id, address: *const Address, q: u32, qd: *const c_void, size: *mut u32, data: *mut c_void,
    ) -> i32;
    pub fn AudioObjectSetPropertyData(
        id: Id, address: *const Address, q: u32, qd: *const c_void, size: u32, data: *const c_void,
    ) -> i32;
    pub fn AudioObjectAddPropertyListener(id: Id, address: *const Address, proc: Listener, data: *mut c_void) -> i32;
    pub fn AudioObjectRemovePropertyListener(id: Id, address: *const Address, proc: Listener, data: *mut c_void) -> i32;
}

/// A property that is one plain value.
pub fn get<T: Copy + Default>(id: Id, at: Address) -> Option<T> {
    let mut value = T::default();
    let mut size = size_of::<T>() as u32;
    let read = unsafe {
        AudioObjectGetPropertyData(id, &at, 0, std::ptr::null(), &mut size, (&raw mut value).cast())
    };
    (read == 0).then_some(value)
}

pub fn set<T>(id: Id, at: Address, value: T) -> bool {
    let size = size_of::<T>() as u32;
    unsafe { AudioObjectSetPropertyData(id, &at, 0, std::ptr::null(), size, (&raw const value).cast()) == 0 }
}

pub fn settable(id: Id, at: Address) -> bool {
    let mut yes = 0;
    unsafe { AudioObjectHasProperty(id, &at) != 0 && AudioObjectIsPropertySettable(id, &at, &mut yes) == 0 && yes != 0 }
}

pub fn list(id: Id, at: Address) -> Vec<Id> {
    let mut size = 0;
    unsafe {
        if AudioObjectGetPropertyDataSize(id, &at, 0, std::ptr::null(), &mut size) != 0 {
            return vec![];
        }
        let mut all = vec![0; size as usize / size_of::<Id>()];
        if AudioObjectGetPropertyData(id, &at, 0, std::ptr::null(), &mut size, all.as_mut_ptr().cast()) != 0 {
            return vec![];
        }
        all.truncate(size as usize / size_of::<Id>());
        all
    }
}

pub fn text(id: Id, at: Address) -> Option<String> {
    let mut value: CFStringRef = std::ptr::null();
    let mut size = size_of::<CFStringRef>() as u32;
    unsafe {
        let read = AudioObjectGetPropertyData(id, &at, 0, std::ptr::null(), &mut size, (&raw mut value).cast());
        if read != 0 {
            return None;
        }
        let text = cf::read_string(value);
        // The caller owns what it was given.
        if !value.is_null() {
            cf::CFRelease(value);
        }
        text
    }
}

pub fn default_output() -> Option<Id> {
    get(SYSTEM, address(b"dOut", GLOBAL)).filter(|d| *d != 0)
}

pub fn default_input() -> Option<Id> {
    get(SYSTEM, address(b"dIn ", GLOBAL)).filter(|d| *d != 0)
}

pub fn devices() -> Vec<Id> {
    list(SYSTEM, address(b"dev#", GLOBAL))
}

/// Whether another program is putting out sound. Before macOS 14.2 there is no
/// telling, so it counts as yes.
pub fn sounding() -> bool {
    let all = list(SYSTEM, address(b"prs#", GLOBAL));
    all.is_empty()
        || all.into_iter().any(|object| {
            get::<u32>(object, address(b"piro", GLOBAL)).is_some_and(|v| v != 0)
                && get::<i32>(object, address(b"ppid", GLOBAL)) != Some(std::process::id() as i32)
        })
}

/// Programs that have something to do with sound.
pub struct Process {
    pub pid: u32,
    pub listening: bool,
}

pub fn processes() -> Vec<Process> {
    list(SYSTEM, address(b"prs#", GLOBAL))
        .into_iter()
        .filter_map(|object| {
            let pid: i32 = get(object, address(b"ppid", GLOBAL))?;
            Some(Process {
                pid: pid as u32,
                listening: get::<u32>(object, address(b"piri", GLOBAL)).is_some_and(|v| v != 0),
            })
        })
        .collect()
}
