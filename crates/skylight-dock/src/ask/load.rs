//! How busy the computer is, and how full its memory.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

/// Counts between two looks.
#[derive(Default)]
pub struct Load(Option<(u64, u64)>);

/// Percent of the time between two looks, each with the time at rest and all of it.
fn busy(was: (u64, u64), now: (u64, u64)) -> Option<u32> {
    let (rest, all) = (now.0.checked_sub(was.0)?, now.1.checked_sub(was.1)?);
    (all > 0).then(|| (100 - (rest.min(all) * 100 / all)) as u32)
}

impl Load {
    /// Percent of the processor since the last look, and of the memory.
    pub fn read(&mut self) -> (Option<u32>, u32) {
        let (mut rest, mut own, mut apps) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        let number = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        // What Windows itself took has the time at rest in it.
        let now = unsafe { GetSystemTimes(Some(&mut rest), Some(&mut own), Some(&mut apps)) }.ok().map(|_| (number(rest), number(own) + number(apps)));
        let was = std::mem::replace(&mut self.0, now);
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = unsafe { GlobalMemoryStatusEx(&mut memory) };
        (was.zip(now).and_then(|(a, b)| busy(a, b)), memory.dwMemoryLoad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts_what_is_between_two_looks() {
        assert_eq!((busy((0, 0), (75, 100)), busy((50, 100), (50, 200)), busy((5, 9), (5, 9)), busy((9, 9), (0, 0))), (Some(25), Some(100), None, None));
        let mut l = Load::default();
        let first = l.read();
        std::thread::sleep(std::time::Duration::from_millis(120));
        let then = l.read();
        println!("{first:?} {then:?}");
        assert!(first.0.is_none() && then.0.is_some_and(|b| b <= 100) && (1..=100).contains(&then.1));
    }
}
