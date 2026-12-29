//! Text on the clipboard.

use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;

const TEXT: u32 = 13;

pub fn read(owner: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
        let text = GetClipboardData(TEXT).ok().and_then(|block| {
            let block = HGLOBAL(block.0);
            let start = GlobalLock(block) as *const u16;
            (!start.is_null()).then(|| {
                // The block may lack the zero that should end it.
                let all = std::slice::from_raw_parts(start, GlobalSize(block) / 2);
                let text = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or(&[]));
                let _ = GlobalUnlock(block);
                text
            })
        });
        let _ = CloseClipboard();
        text
    }
}

pub fn copy(owner: HWND, text: &str) {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return;
        }
        if let Ok(block) = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2) {
            let to = GlobalLock(block) as *mut u16;
            if !to.is_null() {
                std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
                let _ = GlobalUnlock(block);
                let _ = EmptyClipboard();
                // From then on it belongs to Windows.
                let _ = SetClipboardData(TEXT, Some(HANDLE(block.0)));
            }
        }
        let _ = CloseClipboard();
    }
}
