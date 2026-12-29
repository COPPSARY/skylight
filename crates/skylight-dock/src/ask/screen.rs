//! How bright the built-in screen is.

use windows::core::{w, Owned, Result};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;

const LEVELS: u32 = 0x23_0494;
const READ: u32 = 0x23_0498;
const WRITE: u32 = 0x23_049c;
/// For both, by the mains and by the battery.
const BOTH: u8 = 3;

pub struct Screen {
    screen: Owned<HANDLE>,
    /// The levels that it has, from dark to bright.
    levels: Vec<u8>,
}

impl Screen {
    /// None without a screen of its own, such as on a desktop computer.
    pub fn open() -> Option<Self> {
        let open = || unsafe { CreateFileW(w!("\\\\.\\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) };
        let mut me = Self { screen: unsafe { Owned::new(open().ok()?) }, levels: vec![0; 256] };
        let n = me.talk(LEVELS, &[], 256).ok()?;
        me.levels = n;
        me.levels.sort_unstable();
        (me.levels.len() > 1 && me.read().is_some()).then_some(me)
    }

    fn talk(&self, what: u32, say: &[u8], room: usize) -> Result<Vec<u8>> {
        let (mut out, mut n) = (vec![0u8; room], 0);
        unsafe {
            DeviceIoControl(
                *self.screen, what, (!say.is_empty()).then(|| say.as_ptr().cast()), say.len() as u32,
                (room > 0).then(|| out.as_mut_ptr().cast()), room as u32, Some(&mut n), None,
            )?;
        }
        out.truncate(n as usize);
        Ok(out)
    }

    /// From 0 to 1.
    pub fn read(&self) -> Option<f32> {
        let now = self.talk(READ, &[], 3).ok()?;
        // Which source of power it goes by, then the level for each.
        let level = *now.get(if now.first()? & 1 != 0 { 1 } else { 2 })?;
        Some(level as f32 / (*self.levels.last()?).max(1) as f32)
    }

    pub fn set(&self, to: f32) {
        let level = nearest(&self.levels, to);
        let _ = self.talk(WRITE, &[BOTH, level, level], 0);
    }
}

/// The level that is closest to a part of the brightest one.
fn nearest(levels: &[u8], to: f32) -> u8 {
    let want = to.clamp(0.0, 1.0) * levels.last().copied().unwrap_or(100) as f32;
    levels.iter().copied().min_by(|a, b| (*a as f32 - want).abs().total_cmp(&(*b as f32 - want).abs())).unwrap_or(100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_the_nearest_level() {
        let all: Vec<u8> = (0..=100).collect();
        assert_eq!((nearest(&all, 0.0), nearest(&all, 0.504), nearest(&all, 9.0)), (0, 50, 100));
        assert_eq!((nearest(&[10, 40, 100], 0.2), nearest(&[10, 40, 100], 0.31)), (10, 40));
    }

    #[test]
    fn reading_changes_nothing() {
        let Some(s) = Screen::open() else { return };
        println!("{:?} of {}", s.read(), s.levels.len());
        assert_eq!(s.read(), Screen::open().unwrap().read());
    }
}
