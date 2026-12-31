//! Two windows: a click-through one for pixels and an invisible one for input
//! that always matches the island, so nothing around it blocks the desktop.

use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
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

/// Some touchpad drivers only move sideways in a window that has a scroll bar
/// for it, so the island says it has one. `bare` keeps it from taking room.
const INPUT: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_HSCROLL.0);

/// Answers what Windows asks about the edge of the input window: there is none.
pub fn bare(m: u32) -> Option<LRESULT> {
    match m {
        WM_NCCALCSIZE | WM_NCPAINT => Some(LRESULT(0)),
        WM_NCHITTEST => Some(LRESULT(HTCLIENT as isize)),
        _ => None,
    }
}

/// How far a scroll bar message moves to the side, in the units of a wheel.
/// Drivers may send these in place of a wheel.
pub fn barred(w: WPARAM) -> Option<f32> {
    match SCROLLBAR_COMMAND((w.0 & 0xffff) as i32) {
        SB_LINELEFT => Some(-40.0),
        SB_LINERIGHT => Some(40.0),
        SB_PAGELEFT => Some(-80.0),
        SB_PAGERIGHT => Some(80.0),
        _ => None,
    }
}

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

/// Tallest an island may get: down to the taskbar, with some air.
pub fn tallest(scale: f32) -> f32 {
    let mut area = RECT::default();
    let read = unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    let bottom = if read.is_ok() && area.bottom > 0 { area.bottom as f32 / scale } else { 640.0 };
    (bottom - TOP - 24.0).max(CANVAS.1 - 40.0)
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
                common, w!("SkylightInput"), w!("Skylight Input"), INPUT,
                0, 0, 1, 1, None, None, Some(instance), None,
            )?;
            // Alpha 1 is invisible but still receives the mouse.
            SetLayeredWindowAttributes(input, COLORREF(0), 1, LWA_ALPHA)?;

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
        let (x, y) = (self.origin() + self.px(left), self.px(self.top()));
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

    /// Puts the canvas at the top centre of the main display.
    pub fn place(&self) -> Result<()> {
        let (w, h) = (self.px(CANVAS.0), self.px(self.room));
        unsafe {
            SetWindowPos(
                self.visual, Some(HWND_TOPMOST), self.origin(), self.px(self.top()), w, h, SWP_NOACTIVATE,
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
                self.origin() + self.px(left), top, self.px(width), height,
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
        (unsafe { GetSystemMetrics(SM_CXSCREEN) } - self.px(CANVAS.0)) / 2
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

    /// Touchpad drivers look for the scroll bar, and nobody else may notice it.
    #[test]
    fn the_scroll_bar_takes_no_room() {
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            bare(m).unwrap_or_else(|| unsafe { DefWindowProcW(h, m, w, l) })
        }
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).unwrap().into();
            let name = w!("SkylightInputTest");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: name, ..Default::default() });
            let window = CreateWindowExW(WS_EX_NOACTIVATE, name, name, INPUT, 0, 0, 1, 1, None, None, Some(instance), None).unwrap();
            for (width, height) in [(300, 200), (180, 37), (180, 2)] {
                SetWindowPos(window, None, 40, 8, width, height, SWP_NOACTIVATE | SWP_NOZORDER).unwrap();
                let mut inside = RECT::default();
                GetClientRect(window, &mut inside).unwrap();
                assert_eq!((inside.right, inside.bottom), (width, height));
                // The lowest row, where the bar would be.
                let spot = LPARAM(((8 + height as isize - 1) << 16) | 60);
                assert_eq!(SendMessageW(window, WM_NCHITTEST, None, Some(spot)).0, HTCLIENT as isize);
            }
            assert_ne!(GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_HSCROLL.0, 0);
            DestroyWindow(window).unwrap();
        }
    }

    #[test]
    fn scroll_bar_messages_move_to_the_side() {
        let moved = |command: SCROLLBAR_COMMAND| barred(WPARAM(command.0 as usize | 7 << 16));
        assert!(moved(SB_LINERIGHT) > Some(0.0) && moved(SB_PAGERIGHT) > moved(SB_LINERIGHT));
        assert_eq!(moved(SB_LINELEFT), moved(SB_LINERIGHT).map(|by| -by));
        assert_eq!(moved(SB_ENDSCROLL), None);
    }
}
