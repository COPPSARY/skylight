//! Gives memory back while the glass rests.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

#[repr(C)]
struct Optimize {
    version: u32,
    flags: u32,
}

const HEAP_OPTIMIZE_RESOURCES: u32 = 3;

#[link(name = "kernel32")]
extern "system" {
    fn GetProcessHeap() -> HANDLE;
    fn HeapCompact(heap: HANDLE, flags: u32) -> usize;
    fn HeapSetInformation(heap: HANDLE, class: u32, info: *const Optimize, size: usize) -> i32;
}

/// Frees what the heaps keep for later. Nothing in use gets slower.
pub fn ease() {
    let all = Optimize { version: 1, flags: 0 };
    unsafe {
        HeapSetInformation(HANDLE::default(), HEAP_OPTIMIZE_RESOURCES, &all, size_of::<Optimize>());
        HeapCompact(GetProcessHeap(), 0);
    }
}

/// The same, then lets go of every page. Those that are needed come back on first
/// use, which takes too little time to see.
pub fn rest() {
    ease();
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn everything_is_still_there_afterwards() {
        let kept: Vec<Vec<u8>> = (0..64u8).map(|i| vec![i; 40_000]).collect();
        drop((0..500).map(|_| vec![1u8; 9_000]).collect::<Vec<_>>());
        super::rest();
        assert!(kept.iter().enumerate().all(|(i, v)| v.iter().all(|b| *b == i as u8)));
    }
}
