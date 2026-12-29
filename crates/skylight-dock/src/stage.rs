//! The windows of the dock. One shows everything and lets every click through.
//! Others show nothing and take the clicks, and are only as large as what can be
//! clicked, so nothing around the dock blocks the desktop.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::OnceLock;
use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Sent by the shell, such as when something fills the whole screen.
pub const SHELL: u32 = WM_USER + 1;
/// Asks the dock to end.
pub const QUIT: u32 = WM_APP + 3;

/// Another name while testing, so that a dock in use stays as it is. A dock on another
/// screen has names of its own as well.
pub fn named(name: &str) -> HSTRING {
    let own = BESIDE.get().map(|b| format!("{name}@{}", b.replace('\\', ""))).unwrap_or_else(|| name.into());
    HSTRING::from(if trying() { format!("Try{own}") } else { own })
}

/// What Windows calls the screen of this dock, if that is not the main one.
static BESIDE: OnceLock<String> = OnceLock::new();
/// There are docks on the other screens, so this one is only for its own windows.
static SHARED: AtomicBool = AtomicBool::new(false);
/// The left end, the top and the size of the screen. Everywhere else it begins at 0.
static AREA: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];

/// This dock is for another screen than the main one.
pub fn settle_on(screen: &str) {
    let _ = BESIDE.set(screen.into());
    share(true);
}

pub fn beside() -> bool {
    BESIDE.get().is_some()
}

pub fn share(on: bool) {
    SHARED.store(on, Relaxed);
}

/// A part of the main screen that a test takes for a screen.
fn pretended(name: &str) -> Option<RECT> {
    let all: Vec<i32> = name.strip_prefix("try:").filter(|_| cfg!(debug_assertions))?.split(',').filter_map(|n| n.parse().ok()).collect();
    let [x, y, w, h] = all[..] else { return None };
    Some(RECT { left: x, top: y, right: x + w, bottom: y + h })
}

/// All screens with their names. The main one is where Windows counts from.
pub fn screens() -> Vec<(HMONITOR, String, RECT)> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL {
        let mut about = MONITORINFOEXW::default();
        about.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(m, (&raw mut about).cast()) }.as_bool() {
            let name = String::from_utf16_lossy(&about.szDevice).trim_end_matches('\0').to_string();
            unsafe { (*(to.0 as *mut Vec<(HMONITOR, String, RECT)>)).push((m, name, about.monitorInfo.rcMonitor)) };
        }
        BOOL(1)
    }
    let mut all = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut all as isize)) };
    all
}

/// Names of those that are not the main one.
pub fn others() -> Vec<String> {
    #[cfg(debug_assertions)]
    if let Ok(name) = std::env::var("DOCK_SCREEN") {
        return vec![name];
    }
    screens().into_iter().filter(|s| (s.2.left, s.2.top) != (0, 0)).map(|s| s.1).collect()
}

fn monitor() -> HMONITOR {
    let own = BESIDE.get().and_then(|b| screens().into_iter().find(|s| s.1 == *b)).map(|s| s.0);
    own.unwrap_or_else(|| unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

/// Finds out where the screen is now. False if it is gone.
pub fn find() -> bool {
    let at = match BESIDE.get() {
        Some(b) => pretended(b).or_else(|| screens().into_iter().find(|s| s.1 == *b).map(|s| s.2)),
        None => Some(unsafe { RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) } }),
    };
    let Some(r) = at else { return false };
    AREA.iter().zip([r.left, r.top, r.right - r.left, r.bottom - r.top]).for_each(|(a, v)| a.store(v, Relaxed));
    true
}

/// How large everything is on this screen.
pub fn scale() -> f32 {
    let mut dpi = (0, 0);
    if beside() && unsafe { GetDpiForMonitor(monitor(), MDT_EFFECTIVE_DPI, &mut dpi.0, &mut dpi.1) }.is_ok() {
        return dpi.0 as f32 / 96.0;
    }
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

fn corner() -> (i32, i32) {
    (AREA[0].load(Relaxed), AREA[1].load(Relaxed))
}

/// From what Windows says to a place on this screen, and the other way round.
pub fn here((x, y): (i32, i32)) -> (i32, i32) {
    let (left, top) = corner();
    (x - left, y - top)
}

pub fn moved(r: RECT, (x, y): (i32, i32)) -> RECT {
    RECT { left: r.left + x, top: r.top + y, right: r.right + x, bottom: r.bottom + y }
}

pub fn local(r: RECT) -> RECT {
    let (x, y) = corner();
    moved(r, (-x, -y))
}

pub fn global(r: RECT) -> RECT {
    moved(r, corner())
}

/// Whether a window is on this screen.
pub fn holds(window: HWND) -> bool {
    if BESIDE.get().is_some_and(|b| pretended(b).is_some()) {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(window, &mut r) };
        let r = local(r);
        let (w, h) = screen();
        return inside(&RECT { left: 0, top: 0, right: w, bottom: h }, ((r.left + r.right) / 2, (r.top + r.bottom) / 2));
    }
    unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) == monitor() }
}

/// Whether it belongs into this dock.
pub fn takes(window: HWND) -> bool {
    !SHARED.load(Relaxed) || holds(window)
}

pub fn trying() -> bool {
    cfg!(debug_assertions) && std::env::var_os("DOCK_TRY").is_some()
}

pub struct Windows {
    pub visual: HWND,
    /// Takes the clicks on the dock, and hears all news.
    pub input: HWND,
    /// Takes those on the status items.
    pub side: HWND,
}

pub fn register(proc: WNDPROC, panel: WNDPROC) -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let all: [(&str, WNDPROC); 5] = [
            ("SkylightDockFlight", Some(nothing)),
            ("SkylightDockVisual", Some(nothing)), ("SkylightDockInput", proc), ("SkylightDockSide", proc), ("SkylightDockPanel", panel),
        ];
        for (name, proc) in all {
            let name = named(name);
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: proc,
                hInstance: instance,
                lpszClassName: PCWSTR(name.as_ptr()),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            });
        }
    }
    Ok(())
}

pub fn make(class: &str, name: PCWSTR, style: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | style, &named(class), name, WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None)
    }
}

impl Windows {
    pub fn create() -> Result<Self> {
        let input = |class: &str| -> Result<HWND> {
            let window = make(class, w!("Skylight Dock Input"), WS_EX_LAYERED | WS_EX_NOACTIVATE)?;
            // Nobody sees it, but the mouse still finds it.
            unsafe { SetLayeredWindowAttributes(window, COLORREF(0), 1, LWA_ALPHA)? };
            Ok(window)
        };
        let visual = make(
            "SkylightDockVisual", w!("Skylight Dock"),
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
        )?;
        Ok(Self { visual, input: input("SkylightDockInput")?, side: input("SkylightDockSide")? })
    }

    /// Becomes an app bar, so that Windows keeps space free for it, and says when
    /// something fills the whole screen.
    pub fn join(&self) {
        if trying() {
            return;
        }
        unsafe { SHAppBarMessage(ABM_NEW, &mut self.bar()) };
    }

    pub fn part(&self) {
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut self.bar()) };
    }

    /// Lets other windows have all of the screen.
    pub fn free(&self) {
        if !trying() {
            self.part();
            // Still there, to hear when something fills the whole screen.
            self.join();
        }
    }

    /// Keeps other windows above `top`, in pixels.
    pub fn reserve(&self, top: i32) {
        if trying() {
            return;
        }
        let (w, h) = screen();
        let mut bar = self.bar();
        bar.uEdge = ABE_BOTTOM;
        bar.rc = global(RECT { left: 0, top, right: w, bottom: h });
        unsafe {
            // Moved up to where the taskbar starts, as that keeps its own space.
            SHAppBarMessage(ABM_QUERYPOS, &mut bar);
            bar.rc.top = (corner().1 + top).min(bar.rc.bottom);
            SHAppBarMessage(ABM_SETPOS, &mut bar);
        }
    }

    fn bar(&self) -> APPBARDATA {
        APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: self.input, uCallbackMessage: SHELL, ..Default::default() }
    }

    /// Stops taking clicks while it can still be seen.
    pub fn catch(&self, on: bool) {
        for window in [self.input, self.side] {
            let _ = unsafe { ShowWindow(window, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        }
    }

    pub fn show(&self, on: bool, side: bool) {
        for (window, on) in [(self.visual, on), (self.input, on), (self.side, on && side)] {
            let _ = unsafe { ShowWindow(window, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        }
    }
}

/// Puts a window where `area` is, above all others.
pub fn put(window: HWND, area: RECT) {
    let area = global(area);
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let _ = unsafe { SetWindowPos(window, Some(HWND_TOPMOST), area.left, area.top, w, h, SWP_NOACTIVATE) };
}

pub fn screen() -> (i32, i32) {
    (AREA[2].load(Relaxed), AREA[3].load(Relaxed))
}

/// Where a test pretends that the pointer is.
#[cfg(debug_assertions)]
pub static POSE: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);
#[cfg(debug_assertions)]
pub const POSED: u32 = WM_APP + 9;
#[cfg(debug_assertions)]
pub const HAULED: u32 = WM_APP + 10;

pub fn pointer() -> (i32, i32) {
    #[cfg(debug_assertions)]
    if let Some(at) = POSE.lock().ok().and_then(|p| *p) {
        return at;
    }
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    here((p.x, p.y))
}

/// Asks to hear when the pointer leaves the window.
pub fn watch_leave(window: HWND) {
    #[cfg(debug_assertions)]
    if POSE.lock().is_ok_and(|p| p.is_some()) {
        return;
    }
    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
    let _ = unsafe { TrackMouseEvent(&mut track) };
}

/// Whether `large` has all of `small` in it.
pub fn around(large: &RECT, small: &RECT) -> bool {
    large.left <= small.left && large.top <= small.top && large.right >= small.right && large.bottom >= small.bottom
}

pub fn inside(r: &RECT, (x, y): (i32, i32)) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub fn meets(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Whether the mouse was clicked since this was last asked.
pub fn clicked() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) != 0 }
}

/// Tells the dock that already runs.
pub fn tell(what: u32) -> bool {
    unsafe {
        let Ok(window) = FindWindowW(&named("SkylightDockInput"), None) else { return false };
        PostMessageW(Some(window), what, WPARAM(0), LPARAM(0)).is_ok()
    }
}

unsafe extern "system" fn nothing(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}
