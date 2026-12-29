//! News from other threads, for the one that has the windows.

use crate::behind::Shot;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Sent when something waits here.
pub const NEWS: u32 = WM_APP;

/// Whose glass it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Dock,
    Panel,
}

pub enum Event {
    Behind(Pane, Box<Shot>),
    /// What the helper found out.
    Help(serde_json::Value),
    /// Something about the status items changed.
    Status,
    /// Sound comes out of something else now.
    Speaker,
    /// The apps that can be heard, whenever one begins or ends.
    Voices(Vec<crate::voices::Voice>),
    /// A shortcut of Windows that the dock answers.
    Shortcut(crate::keys::Shortcut),
    /// A shortcut that may switch the keyboard was pressed.
    Typing,
    /// A dock on another screen changed what is kept, or ended.
    Pins,
    Other,
    /// Skylight tells how something is now.
    Told(String, serde_json::Value),
    /// A button in Skylight that belongs to the dock.
    Do(String),
    /// Skylight is gone, or does not want the dock any more.
    Over,
    /// A window arrived in its icon, or came out of it.
    Landed(isize, bool),
}

static WAITING: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn wake(window: HWND) {
    WINDOW.store(window.0 as isize, Relaxed);
    // Skylight may have said something before there was a window.
    if !WAITING.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
        let _ = unsafe { PostMessageW(Some(window), NEWS, WPARAM(0), LPARAM(0)) };
    }
}

pub fn post(event: Event) {
    let mut all = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    all.push(event);
    if all.len() == 1 {
        let window = HWND(WINDOW.load(Relaxed) as _);
        let _ = unsafe { PostMessageW(Some(window), NEWS, WPARAM(0), LPARAM(0)) };
    }
}

pub fn take() -> Vec<Event> {
    std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()))
}
