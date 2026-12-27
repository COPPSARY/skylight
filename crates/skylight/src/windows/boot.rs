//! Starting up on Windows.

use crate::{app, config, connect, sources, window};
use windows::core::{w, Result};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION};

pub fn package_family() -> Option<&'static str> {
    use std::sync::OnceLock;
    use windows::core::PWSTR;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;

    static FAMILY: OnceLock<Option<String>> = OnceLock::new();
    FAMILY.get_or_init(|| {
        let mut name = [0u16; 128];
        let mut len = name.len() as u32;
        unsafe { GetCurrentPackageFamilyName(&mut len, Some(PWSTR(name.as_mut_ptr()))) }.ok().ok()?;
        String::from_utf16(&name[..len as usize - 1]).ok()
    }).as_deref()
}

pub fn main() -> Result<()> {
    if std::env::args().any(|a| a == "--disconnect") {
        connect::leave();
        sources::voice::forget();
        return Ok(());
    }
    if !connect::complete() {
        crate::i18n::set(config::Config::load().lang);
        // Opened inside the zip, which unpacks this one file only.
        let text = windows::core::HSTRING::from(crate::i18n::tr("Please unpack the whole zip first, then open Install in the unpacked folder."));
        let title = windows::core::HSTRING::from("Skylight");
        unsafe { MessageBoxW(None, &text, &title, MB_ICONINFORMATION) };
        return Ok(());
    }
    unsafe {
        let _single = CreateMutexW(None, true, w!("SkylightSingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // After a restart the old process may still be on its way out.
            let again = std::env::args().any(|a| a == app::AGAIN);
            if !again {
                window::call_running();
                return Ok(());
            }
            if WaitForSingleObject(_single, 5000) == WAIT_TIMEOUT {
                return Ok(());
            }
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    }
    config::adopt();
    app::run()
}
