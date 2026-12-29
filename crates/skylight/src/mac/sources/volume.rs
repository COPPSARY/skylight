//! Master volume and the list of outputs.

use super::audio::{self, address, Address, Id, GLOBAL, OUTPUT, SYSTEM};
use super::{post, Event};
use std::ffi::c_void;
use windows::core::{Error, Result};

pub struct Output {
    id: Id,
    pub name: String,
    pub current: bool,
}

/// The volume of all channels together.
pub(super) const VOLUME: Address = address(b"vmvc", OUTPUT);
pub(super) const MUTE: Address = address(b"mute", OUTPUT);
/// Devices with no volume of their own answer to each channel.
pub(super) const LEFT: Address = Address { element: 1, ..address(b"volm", OUTPUT) };
const RIGHT: Address = Address { element: 2, ..address(b"volm", OUTPUT) };
const WATCHED: [Address; 2] = [VOLUME, MUTE];

pub struct Volume {
    device: Option<Id>,
}

unsafe extern "C" fn heard(_: Id, _: u32, _: *const Address, _: *mut c_void) -> i32 {
    post(Event::Volume);
    0
}

impl Volume {
    pub fn new() -> Result<Self> {
        Ok(Self { device: None })
    }

    /// Binds to the current default output. Call when the view opens.
    pub fn open(&mut self) {
        self.close();
        self.device = audio::default_output();
        if let Some(device) = self.device {
            for at in WATCHED {
                unsafe { audio::AudioObjectAddPropertyListener(device, &at, heard, std::ptr::null_mut()) };
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(device) = self.device.take() {
            for at in WATCHED {
                unsafe { audio::AudioObjectRemovePropertyListener(device, &at, heard, std::ptr::null_mut()) };
            }
        }
    }

    pub fn get(&self) -> f32 {
        let Some(device) = self.device else { return 0.0 };
        if audio::get::<u32>(device, MUTE).is_some_and(|m| m != 0) {
            return 0.0;
        }
        audio::get::<f32>(device, VOLUME).or_else(|| audio::get(device, LEFT)).unwrap_or(0.0)
    }

    pub fn set(&self, to: f32) {
        let Some(device) = self.device else { return };
        let to = to.clamp(0.0, 1.0);
        if !audio::set(device, VOLUME, to) {
            audio::set(device, LEFT, to);
            audio::set(device, RIGHT, to);
        }
        audio::set(device, MUTE, 0u32);
    }

    pub fn outputs(&self) -> Result<Vec<Output>> {
        let current = audio::default_output();
        Ok(audio::devices()
            .into_iter()
            .filter(|d| !audio::list(*d, address(b"stm#", OUTPUT)).is_empty())
            // Ones made to listen in are hidden from the sound settings too.
            .filter(|d| audio::get::<u32>(*d, address(b"hidn", GLOBAL)).unwrap_or(0) == 0)
            .filter_map(|id| {
                let name = audio::text(id, address(b"lnam", GLOBAL))?;
                Some(Output { id, name, current: Some(id) == current })
            })
            .collect())
    }

    /// Makes `output` the default for every kind of sound.
    pub fn choose(&mut self, output: &Output) -> Result<()> {
        if !audio::set(SYSTEM, address(b"dOut", GLOBAL), output.id) {
            return Err(Error::new("the output could not be changed"));
        }
        audio::set(SYSTEM, address(b"sOut", GLOBAL), output.id);
        self.open();
        Ok(())
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_are_listed_with_one_in_use() {
        let all = Volume::new().unwrap().outputs().unwrap();
        // A computer without any output is possible, but then none is current.
        assert!(all.iter().filter(|o| o.current).count() <= 1);
        assert!(all.iter().all(|o| !o.name.is_empty()));
    }
}
