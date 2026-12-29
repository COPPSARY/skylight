//! The taskbar of Windows. It stays where it is, but nobody can see or click it:
//! so Windows still opens its menus there and still puts numbers on its buttons,
//! which the dock reads. Hiding it for real would stop both.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::*;

const GHOST: isize = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;

pub fn window() -> Option<HWND> {
    // A test leaves it to the dock in use.
    if crate::stage::trying() || crate::stage::beside() {
        return None;
    }
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok()
}

/// Those on the other screens.
fn others() -> Vec<HWND> {
    if crate::stage::trying() {
        return vec![];
    }
    let next = |last: Option<HWND>| unsafe { FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) }.ok();
    std::iter::successors(next(None), |b| next(Some(*b))).take(16).collect()
}

/// The one on the screen of this dock.
pub fn standing() -> Option<HWND> {
    if crate::stage::beside() { others().into_iter().find(|b| crate::stage::holds(*b)) } else { window() }
}

/// Whether it is out of sight now.
pub fn hidden() -> bool {
    window().is_some_and(unseen)
}

fn unseen(bar: HWND) -> bool {
    let (mut alpha, mut how) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    let read = unsafe { GetLayeredWindowAttributes(bar, None, Some(&mut alpha), Some(&mut how)) };
    read.is_ok() && how.contains(LWA_ALPHA) && alpha == 0
}

/// With `all`, those on other screens as well.
pub fn hide(all: bool) {
    let Some(bar) = window() else { return };
    ghost(bar);
    others().into_iter().for_each(if all { ghost } else { show });
    make_room(bar);
}

fn ghost(bar: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(bar, GWL_EXSTYLE);
        if style & GHOST != GHOST {
            SetWindowLongPtrW(bar, GWL_EXSTYLE, style | GHOST);
        }
        let _ = SetLayeredWindowAttributes(bar, COLORREF(0), 0, LWA_ALPHA);
    }
}

/// Remembers how the taskbar was, also if this program can not put it back itself.
fn note() -> std::path::PathBuf {
    crate::config::home().join("taskbar")
}

/// The taskbar keeps its place free even if nobody sees it. So it is told to hide by
/// itself, unless the user has it that way already.
fn make_room(bar: HWND) {
    let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: bar, ..Default::default() };
    let now = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) } as u32;
    if now & ABS_AUTOHIDE != 0 {
        return;
    }
    // Only if that can be undone.
    if std::fs::write(note(), now.to_string()).is_ok() {
        data.lParam = LPARAM((now | ABS_AUTOHIDE) as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
    }
}

fn give_back(bar: HWND) {
    let Some(was) = std::fs::read_to_string(note()).ok().and_then(|t| t.trim().parse::<u32>().ok()) else { return };
    let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: bar, lParam: LPARAM(was as isize), ..Default::default() };
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
    let _ = std::fs::remove_file(note());
}

/// Puts it back as Windows made it. Does nothing if it is not hidden.
pub fn restore() {
    let Some(bar) = window() else { return };
    crate::tray::seen(true);
    give_back(bar);
    show(bar);
    others().into_iter().for_each(show);
}

fn show(bar: HWND) {
    if !unseen(bar) {
        return;
    }
    unsafe {
        let _ = SetLayeredWindowAttributes(bar, COLORREF(0), 255, LWA_ALPHA);
        let style = GetWindowLongPtrW(bar, GWL_EXSTYLE);
        SetWindowLongPtrW(bar, GWL_EXSTYLE, style & !GHOST);
        let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
        let _ = SetWindowPos(bar, None, 0, 0, 0, 0, keep);
    }
}

/// Starts a second, tiny process that waits for this one to end, however that
/// happens, and then brings the taskbar back.
pub fn guard() -> std::io::Result<()> {
    if crate::stage::beside() {
        return Ok(());
    }
    let start = |flags: PROCESS_CREATION_FLAGS| {
        Command::new(std::env::current_exe()?)
            .args(["guard", &std::process::id().to_string()])
            .creation_flags((CREATE_NO_WINDOW | flags).0)
            // It lives longer, and must not hold on to the line to Skylight.
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn()
    };
    // Windows ends the dock together with Skylight, but not this. Not every
    // program that started them allows to ask for that.
    start(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| start(PROCESS_CREATION_FLAGS(0))).map(|_| ())
}

/// What that process does.
pub fn wait(pid: u32) {
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            crate::thrift::rest();
            WaitForSingleObject(process, INFINITE);
            let _ = CloseHandle(process);
        }
        // Another dock may have started meanwhile, which has a guard of its own.
        if FindWindowW(&crate::stage::named("SkylightDockInput"), None).is_err() {
            restore();
        }
    }
}
