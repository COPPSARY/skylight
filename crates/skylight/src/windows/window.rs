//! Two windows: a click-through one for pixels and an invisible one for input
//! that always matches the island, so nothing around it blocks the desktop.

use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Canvas in DIPs. Large enough for the biggest view plus spring overshoot.
pub const CANVAS: (f32, f32) = (820.0, 400.0);
/// Air above the island when it floats. A notch has none.
const TOP: f32 = 8.0;
/// Sent by the shell when a fullscreen app opens or closes.
pub const WM_SHELL: u32 = WM_USER + 1;

/// Sent by a second start of the program, which means the user looks for it.
pub const WM_AGAIN: u32 = WM_APP + 1;

/// Asks the island that already runs to open its settings.
pub fn call_running() {
    unsafe {
        let Ok(window) = FindWindowW(w!("SkylightInput"), None) else { return };
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        // Only the program the user just started may bring a window to the front.
        let _ = AllowSetForegroundWindow(pid);
        let _ = PostMessageW(Some(window), WM_AGAIN, WPARAM(0), LPARAM(0));
    }
}

/// Text on the clipboard.
pub fn clipboard(owner: HWND) -> Option<String> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(block: *mut c_void) -> *const u16;
        fn GlobalUnlock(block: *mut c_void) -> i32;
        fn GlobalSize(block: *mut c_void) -> usize;
    }
    const UNICODE_TEXT: u32 = 13;
    unsafe {
        if OpenClipboard(owner.0) == 0 {
            return None;
        }
        let block = GetClipboardData(UNICODE_TEXT);
        let start = if block.is_null() { std::ptr::null() } else { GlobalLock(block) };
        let text = (!start.is_null()).then(|| {
            // The block may lack the zero that should end it.
            let all = std::slice::from_raw_parts(start, GlobalSize(block) / 2);
            let text = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or(&[]));
            GlobalUnlock(block);
            text
        });
        CloseClipboard();
        text
    }
}

/// Puts text on the clipboard.
pub fn copy(owner: HWND, text: &str) {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, block: *mut c_void) -> *mut c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, size: usize) -> *mut c_void;
        fn GlobalLock(block: *mut c_void) -> *const u16;
        fn GlobalUnlock(block: *mut c_void) -> i32;
        fn GlobalFree(block: *mut c_void) -> *mut c_void;
    }
    const UNICODE_TEXT: u32 = 13;
    const MOVEABLE: u32 = 2;
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(owner.0) == 0 {
            return;
        }
        let block = GlobalAlloc(MOVEABLE, text.len() * 2);
        let to = if block.is_null() { std::ptr::null_mut() } else { GlobalLock(block).cast_mut() };
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
            GlobalUnlock(block);
            EmptyClipboard();
            // From then on it belongs to Windows.
            if SetClipboardData(UNICODE_TEXT, block).is_null() {
                GlobalFree(block);
            }
        }
        CloseClipboard();
    }
}

/// All monitors, each with the bottom of what its taskbar leaves free.
fn monitors() -> Vec<(crate::screen::Screen, i32)> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
        unsafe {
            let all = &mut *(all.0 as *mut Vec<(crate::screen::Screen, i32)>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
                let (mut across, mut down) = (96, 96);
                let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
                let r = info.monitorInfo.rcMonitor;
                let name = String::from_utf16_lossy(&info.szDevice);
                let screen = crate::screen::Screen {
                    id: name.trim_end_matches('\0').trim_start_matches(r"\\.\").to_owned(),
                    x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top,
                    scale: across as f32 / 96.0,
                    // MONITORINFOF_PRIMARY
                    main: info.monitorInfo.dwFlags & 1 != 0,
                };
                all.push((screen, info.monitorInfo.rcWork.bottom));
            }
            BOOL(1)
        }
    }
    let mut all: Vec<(crate::screen::Screen, i32)> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all
}

/// The monitor of the island and the bottom of its free area.
fn monitor() -> (crate::screen::Screen, i32) {
    let all = monitors();
    let screens: Vec<_> = all.iter().map(|m| m.0.clone()).collect();
    let on = crate::screen::current(&screens).map(|s| s.id.clone());
    all.into_iter().find(|m| Some(&m.0.id) == on.as_ref()).unwrap_or_else(|| {
        let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        (crate::screen::Screen { id: String::new(), x: 0, y: 0, width, height, scale: 1.0, main: true }, height)
    })
}

/// Tallest an island may get: down to the taskbar, with some air.
pub fn tallest(scale: f32) -> f32 {
    let (screen, bottom) = monitor();
    let room = if bottom > screen.y { (bottom - screen.y) as f32 / scale } else { 640.0 };
    (room - TOP - 24.0).max(CANVAS.1 - 40.0)
}

/// Picks the screen before there are windows to move.
pub fn prepare(choice: &str) {
    let all: Vec<_> = monitors().into_iter().map(|m| m.0).collect();
    let mut at = POINT::default();
    let pointer = unsafe { GetCursorPos(&mut at) }.ok().map(|_| (at.x, at.y));
    crate::screen::choose(&all, choice, pointer, true);
}

pub struct Windows {
    pub visual: HWND,
    pub input: HWND,
    pub scale: f32,
    /// Height of the canvas now, in DIPs. Grows only for a tall view.
    pub room: f32,
    /// Hangs from the edge of the screen.
    notch: bool,
}

impl Windows {
    pub fn create(proc: WNDPROC) -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let register = |name: PCWSTR, proc| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: proc,
                    hInstance: instance,
                    lpszClassName: name,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    ..Default::default()
                })
            };
            register(w!("SkylightVisual"), Some(pass_through));
            register(w!("SkylightInput"), proc);

            let common = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
            let visual = CreateWindowExW(
                common | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT,
                w!("SkylightVisual"), w!("Skylight"), WS_POPUP,
                0, 0, 1, 1, None, None, Some(instance), None,
            )?;
            let input = CreateWindowExW(
                common, w!("SkylightInput"), w!("Skylight Input"), WS_POPUP,
                0, 0, 1, 1, None, None, Some(instance), None,
            )?;
            // Alpha 1 is invisible but still receives the mouse.
            SetLayeredWindowAttributes(input, COLORREF(0), 1, LWA_ALPHA)?;

            // Moved there first, so that it tells the scale of that monitor.
            let on = monitor().0;
            let _ = SetWindowPos(visual, None, on.x, on.y, 1, 1, SWP_NOACTIVATE | SWP_NOZORDER);
            let me = Self { visual, input, scale: GetDpiForWindow(visual) as f32 / 96.0, room: CANVAS.1, notch: false };
            me.join();
            me.place()?;
            me.show(true);
            Ok(me)
        }
    }

    pub fn top(&self) -> f32 {
        if self.notch { 0.0 } else { TOP }
    }

    /// Windows screens have nothing to wrap around.
    pub fn camera(&self) -> Option<crate::views::Camera> {
        None
    }

    /// Changes between floating and hanging from the edge.
    pub fn hang(&mut self, notch: bool) -> Result<()> {
        self.notch = notch;
        self.place()
    }

    /// Part of the canvas in pixels on the screen, `height` in DIPs.
    pub fn on_screen(&self, left: f32, width: f32, height: f32) -> RECT {
        let (x, y) = (self.origin() + self.px(left), self.edge_y() + self.px(self.top()));
        RECT { left: x, top: y, right: x + self.px(width), bottom: y + self.px(height) }
    }

    /// True while an app window covers part of `area`.
    pub fn covered(&self, area: RECT) -> bool {
        let mut look = Look { area, found: false };
        // Stops early once something is found, which is reported as an error.
        let _ = unsafe { EnumWindows(Some(in_the_way), LPARAM(&mut look as *mut Look as isize)) };
        look.found
    }

    /// Joins as an app bar that reserves no space, only to hear about
    /// fullscreen apps without polling. Needed again if the shell restarts.
    pub fn join(&self) {
        unsafe { SHAppBarMessage(ABM_NEW, &mut Self::bar(self.input)) };
    }

    /// Current scale of the display the island is on.
    pub fn real_scale(&self) -> f32 {
        unsafe { GetDpiForWindow(self.visual) as f32 / 96.0 }
    }

    fn bar(input: HWND) -> APPBARDATA {
        APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: input,
            uCallbackMessage: WM_SHELL,
            ..Default::default()
        }
    }

    pub fn screens(&self) -> Vec<crate::screen::Screen> {
        monitors().into_iter().map(|m| m.0).collect()
    }

    pub fn pointer_anywhere(&self) -> Option<(i32, i32)> {
        let mut at = POINT::default();
        unsafe { GetCursorPos(&mut at) }.ok()?;
        Some((at.x, at.y))
    }

    /// Pointer height on the top edge of the island's monitor.
    pub fn edge_y(&self) -> i32 {
        monitor().0.y
    }

    /// Puts the canvas at the top centre of its monitor.
    pub fn place(&self) -> Result<()> {
        let (w, h) = (self.px(CANVAS.0), self.px(self.room));
        unsafe {
            SetWindowPos(
                self.visual, Some(HWND_TOPMOST), self.origin(), self.edge_y() + self.px(self.top()), w, h, SWP_NOACTIVATE,
            )
        }
    }

    /// Covers `width` x `height` DIPs starting at canvas x `left`.
    /// With `edge` also the air above it.
    pub fn fit_input(&self, left: f32, width: f32, height: f32, edge: bool) -> Result<()> {
        // A hidden island leaves a thin strip on the screen edge to find it by.
        let (top, height) = match (height > 0.0, edge) {
            (false, _) => (0, 2),
            (true, true) => (0, self.px(self.top() + height)),
            (true, false) => (self.px(self.top()), self.px(height)),
        };
        unsafe {
            SetWindowPos(
                self.input, Some(HWND_TOPMOST),
                self.origin() + self.px(left), self.edge_y() + top, self.px(width), height,
                SWP_NOACTIVATE,
            )
        }
    }

    /// Leaves the island out of screenshots and screen sharing.
    pub fn private(&self, on: bool) {
        let what = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        let _ = unsafe { SetWindowDisplayAffinity(self.visual, what) };
    }

    pub fn show(&self, show: bool) {
        for w in [self.visual, self.input] {
            let _ = unsafe { ShowWindow(w, if show { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        }
    }

    /// Lets every click through to what is below, or takes them again.
    pub fn listen(&self, on: bool) {
        unsafe {
            if IsWindowVisible(self.input).as_bool() != on {
                let _ = ShowWindow(self.input, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    /// True while the user works in a window of this app.
    pub fn in_front(&self) -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
        pid == unsafe { GetCurrentProcessId() }
    }

    fn origin(&self) -> i32 {
        let screen = monitor().0;
        screen.x + (screen.width - self.px(CANVAS.0)) / 2
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut Self::bar(self.input)) };
    }
}

struct Look {
    area: RECT,
    found: bool,
}

/// Looks for a normal app window over the island, whichever is in front.
unsafe extern "system" fn in_the_way(h: HWND, look: LPARAM) -> BOOL {
    unsafe {
        let look = &mut *(look.0 as *mut Look);
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return BOOL(1);
        }
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let aside = WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // The settings window shows what the island looks like, so it stays.
        if style & aside.0 != 0 || pid == GetCurrentProcessId() {
            return BOOL(1);
        }
        // Without the invisible edges Windows adds for resizing.
        let mut r = RECT::default();
        let size = size_of::<RECT>() as u32;
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&mut r as *mut RECT).cast(), size).is_err() {
            return BOOL(1);
        }
        if !meets(&r, &look.area) {
            return BOOL(1);
        }
        // Apps that sleep in the background keep a window nobody sees.
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        let mut name = [0u16; 64];
        let len = GetClassNameW(h, &mut name) as usize;
        let desktop = matches!(String::from_utf16_lossy(&name[..len]).as_str(), "Progman" | "WorkerW");
        look.found = cloaked == 0 && !desktop;
        BOOL(!look.found as i32)
    }
}

fn meets(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

unsafe extern "system" fn pass_through(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_that_only_touch_are_not_in_the_way() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let island = r(700, 8, 1200, 45);
        assert!(meets(&r(0, 0, 1920, 1040), &island));
        assert!(meets(&r(1100, 40, 1300, 300), &island));
        assert!(!meets(&r(0, 45, 1920, 1040), &island));
        assert!(!meets(&r(1200, 0, 1920, 1040), &island));
    }
}
