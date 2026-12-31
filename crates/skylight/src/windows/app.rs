//! The windows, timers and messages of Windows. A Mac runs this file too,
//! through the layer that stands in for Windows, with words of its own.

use super::*;
use windows::core::{w, Interface, BOOL};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ABN_FULLSCREENAPP;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{Compositor, ContainerVisual};

/// Fonts that come with Windows and suit small sizes. Inter is built in, so it has no name here.
#[cfg(windows)]
pub(super) const FONTS: [(&str, Option<&str>); 5] = [
    ("Inter", None),
    ("Segoe UI", Some("Segoe UI Variable")),
    ("Bahnschrift", Some("Bahnschrift")),
    ("Georgia", Some("Georgia")),
    ("Consolas", Some("Consolas")),
];
#[cfg(windows)]
pub(super) const STARTUP: &str = "Start with Windows";
#[cfg(windows)]
pub(super) const LIKE_SYSTEM: &str = "Like Windows";
#[cfg(windows)]
pub(super) const UNANIMATED: &str = "Animations are switched off in Windows";

/// The same on a Mac.
#[cfg(target_os = "macos")]
pub(super) const FONTS: [(&str, Option<&str>); 5] = [
    ("Inter", None),
    ("Helvetica", Some("Helvetica Neue")),
    ("Avenir", Some("Avenir Next")),
    ("Georgia", Some("Georgia")),
    ("Menlo", Some("Menlo")),
];
#[cfg(target_os = "macos")]
pub(super) const STARTUP: &str = "Start at login";
#[cfg(target_os = "macos")]
pub(super) const LIKE_SYSTEM: &str = "Like macOS";
#[cfg(target_os = "macos")]
pub(super) const UNANIMATED: &str = "Reduce motion is on in macOS";

/// The window that had the keyboard before the island took it.
pub(super) type Before = HWND;

/// What has to live as long as the island does.
pub(super) struct Host {
    target: DesktopWindowTarget,
    _queue: DispatcherQueueController,
}

impl Host {
    pub(super) fn show(&self, root: &ContainerVisual) -> Result<()> {
        self.target.SetRoot(root)
    }

    /// Sends `WM_APP` when events are waiting.
    pub(super) fn waker(&self, windows: &Windows) -> Box<dyn Fn() + Send + Sync> {
        let window = windows.input.0 as isize;
        Box::new(move || {
            let _ = unsafe { PostMessageW(Some(HWND(window as _)), WM_APP, WPARAM(0), LPARAM(0)) };
        })
    }
}

pub(super) fn open() -> Result<(Windows, Compositor, Host)> {
    let queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    let windows = Windows::create(Some(input_proc))?;
    let compositor = Compositor::new()?;
    let target = unsafe {
        compositor
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(windows.visual, true)?
    };
    Ok((windows, compositor, Host { target, _queue: queue }))
}

pub(super) fn listen() -> Result<()> {
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

pub(super) fn quit() {
    unsafe { PostQuitMessage(0) };
}

/// The button is down, or was since the last call.
pub(super) fn clicked() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) != 0 }
}

/// Asks to hear when the pointer leaves the island.
pub(super) fn watch_leave(windows: &Windows) -> Result<()> {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: windows.input,
        dwHoverTime: 0,
    };
    unsafe { TrackMouseEvent(&mut track) }
}

pub(super) fn pointer() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

impl App {
    /// Takes the keyboard while the user writes, and gives it back after.
    pub(super) fn follow_keys(&mut self) {
        let typing = self.typing();
        unsafe {
            if typing && self.keys.is_none() {
                self.keys = Some(GetForegroundWindow());
                let _ = SetForegroundWindow(self.windows.input);
                let _ = SetFocus(Some(self.windows.input));
            } else if !typing {
                // Not if the user has gone elsewhere by now.
                if let Some(before) = self.keys.take().filter(|_| GetForegroundWindow() == self.windows.input) {
                    let _ = SetForegroundWindow(before);
                }
            }
        }
    }

    pub(super) fn start(&self, timer: Timer, after: Duration) {
        unsafe { SetTimer(Some(self.windows.input), timer as usize, after.as_millis() as u32, None) };
    }

    pub(super) fn stop(&self, timer: Timer) {
        let _ = unsafe { KillTimer(Some(self.windows.input), timer as usize) };
    }

    /// Pointer inside the input window in DIPs, if it is over it.
    pub(super) fn cursor(&self) -> Option<(f32, f32)> {
        let (mut p, mut r) = (POINT::default(), RECT::default());
        unsafe {
            GetCursorPos(&mut p).ok()?;
            GetWindowRect(self.windows.input, &mut r).ok()?;
        }
        let inside = p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
        inside.then(|| ((p.x - r.left) as f32 / self.ui.scale, (p.y - r.top) as f32 / self.ui.scale))
    }
}

/// True when two fingers up scrolls down, the system default.
pub(super) fn touchpad_flipped() -> bool {
    let mut value = 0u32;
    let mut size = 4;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\PrecisionTouchPad"),
            w!("ScrollDirection"), RRF_RT_REG_DWORD, None,
            Some(&mut value as *mut _ as _), Some(&mut size),
        )
    };
    read.is_err() || value == 0
}

/// Message the shell broadcasts after it restarts.
fn shell_restarted() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

pub(super) fn animations_on() -> bool {
    let mut on = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    on.as_bool()
}

const WM_MOUSELEAVE: u32 = 0x02A3;

unsafe extern "system" fn input_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    #[cfg(windows)]
    if let Some(done) = window::bare(m) {
        return done;
    }
    let at = |a: &App| {
        let (x, y) = (l.0 as i16 as f32, (l.0 >> 16) as i16 as f32);
        // With the pointer called for, the air above the island counts too.
        let top = if a.state.peeking() { a.windows.top() } else { 0.0 };
        (x / a.ui.scale + a.area.0 - a.start_x, y / a.ui.scale - top)
    };
    let done = match m {
        WM_MOUSEMOVE => with(|a| { let (x, y) = at(a); a.moved(x, y) }),
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(h) };
            with(|a| { let (x, y) = at(a); a.down(x, y) })
        }
        WM_LBUTTONUP => {
            let done = with(|a| { let (x, y) = at(a); a.up(x, y) });
            let _ = unsafe { ReleaseCapture() };
            done
        }
        WM_MOUSELEAVE => with(App::left_island),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = (w.0 >> 16) as i16 as f32;
            // With Shift, a wheel moves sideways, as everywhere else.
            let shift = m == WM_MOUSEWHEEL && w.0 & 4 != 0;
            with(|a| a.wheel(if shift { -delta } else { delta }, shift || m == WM_MOUSEHWHEEL))
        }
        #[cfg(windows)]
        WM_HSCROLL => window::barred(w).and_then(|by| with(|a| a.wheel(by, true))),
        WM_APP => with(App::drain),
        window::WM_AGAIN => with(|a| a.open_settings(Page::Look)),
        // Not inside `with`, as this lasts until it is dropped.
        #[cfg(windows)]
        crate::drag::WM_DRAG => { crate::drag::run(h); None }
        WM_HOTKEY => with(|a| a.key(w.0)),
        WM_RBUTTONUP => with(App::settings),
        WM_TIMER => with(|a| a.timer(w.0)),
        window::WM_SHELL if w.0 as u32 == ABN_FULLSCREENAPP => with(|a| {
            a.fullscreen = l.0 != 0;
            a.windows.show(!a.unseen());
            a.follow_music();
            a.look()?;
            a.refresh()
        }),
        #[cfg(windows)]
        WM_POWERBROADCAST if w.0 as u32 == PBT_POWERSETTINGCHANGE && unsafe { power::dark(l) }.is_some() => {
            let dark = unsafe { power::dark(l) } == Some(true);
            with(|a| a.sleeps(dark, a.locked))
        }
        #[cfg(windows)]
        WM_POWERBROADCAST if w.0 as u32 == PBT_POWERSETTINGCHANGE && unsafe { switches::lit(l) } => with(App::look_at_switches),
        // Also sent when someone else signs in, which changes nothing here.
        #[cfg(windows)]
        WM_WTSSESSION_CHANGE => match w.0 as u32 {
            WTS_SESSION_LOCK => with(|a| a.sleeps(a.dark, true)),
            WTS_SESSION_UNLOCK => with(|a| a.sleeps(a.dark, false)),
            _ => None,
        },
        WM_POWERBROADCAST if matches!(w.0 as u32, PBT_POWERSETTINGCHANGE | PBT_APMPOWERSTATUSCHANGE) => with(App::powered),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_POWERBROADCAST => with(App::display_changed),
        WM_CHAR => with(|a| a.typed(w.0 as u16)),
        WM_KILLFOCUS => with(App::unfocused),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE | WM_ENDSESSION => { unsafe { PostQuitMessage(0) }; None }
        _ if m == shell_restarted() => with(|a| {
            a.windows.join();
            a.windows.place()?;
            a.refresh()
        }),
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    };
    if let Some(Err(_e)) = done {
        #[cfg(debug_assertions)]
        eprintln!("{_e:?}");
    }
    LRESULT(0)
}

pub(super) fn settings_proc() -> WNDPROC {
    Some(adjust_proc)
}

unsafe extern "system" fn adjust_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let spot = |a: &App| (l.0 as i16 as f32 / a.ui.scale, (l.0 >> 16) as i16 as f32 / a.ui.scale);
    let done = match m {
        WM_MOUSEMOVE => with(|a| {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0,
            };
            unsafe { TrackMouseEvent(&mut track)? };
            let (x, y) = spot(a);
            a.adjust(|s, ui| s.moved(ui, x, y))
        }),
        #[cfg(target_os = "macos")]
        WM_LBUTTONDOWN if with(|a| { let (x, y) = spot(a); a.settings.as_ref().is_some_and(|s| s.grips(x, y)) }) == Some(true) => {
            skylight_mac::host::drag(h);
            None
        }
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(h) };
            with(|a| {
                let (x, y) = spot(a);
                a.adjust(|s, ui| s.down(ui, x, y))
            })
        }
        WM_LBUTTONUP => {
            let done = with(|a| {
                let x = spot(a).0;
                a.adjust(|s, ui| s.up(ui, x))
            });
            let _ = unsafe { ReleaseCapture() };
            done
        }
        WM_MOUSELEAVE => with(|a| a.adjust(|s, ui| s.left(ui).map(|_| None))),
        WM_MOUSEWHEEL => with(|a| a.adjust(|s, ui| s.wheel(ui, (w.0 >> 16) as i16 as f32).map(|_| None))),
        WM_KEYDOWN | WM_SYSKEYDOWN if with(|a| a.settings.as_ref().is_some_and(|s| s.hears(w.0 as u32))) == Some(true) => {
            with(|a| a.adjust(|s, _| Ok(s.key(w.0 as u32))))
        }
        WM_CHAR => with(|a| a.adjust(|s, _| Ok(s.typed(w.0 as u16)))),
        WM_CLOSE => with(App::close_settings),
        // Free places at the top move the window.
        #[cfg(windows)]
        WM_NCHITTEST => {
            let mut at = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
            let _ = unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut at) };
            let free = with(|a| {
                let (x, y) = (at.x as f32 / a.ui.scale, at.y as f32 / a.ui.scale);
                a.settings.as_ref().is_some_and(|s| s.grips(x, y))
            });
            return LRESULT(if free == Some(true) { HTCAPTION } else { HTCLIENT } as isize);
        }
        #[cfg(windows)]
        WM_WINDOWPOSCHANGED => {
            unsafe { crate::settings::follow(h) };
            // It makes the two below from this.
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
        #[cfg(windows)]
        WM_MOVE | WM_SIZE => with(|a| { a.watch_settings(); Ok(()) }),
        WM_ACTIVATE if w.0 & 0xffff != 0 => {
            // Others may have come between it and its shadow, as when all windows
            // are brought back at once.
            #[cfg(windows)]
            unsafe { crate::settings::follow(h) };
            let _ = with(|a| { a.glance(); a.returned() });
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
        WM_ACTIVATE => {
            // Another window takes the keys now, so stop waiting for them.
            with(|a| { a.glance(); a.adjust(|s, _| Ok(if s.listens() { s.key(VK_ESCAPE.0 as u32) } else { None })) });
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    };
    if let Some(Err(_e)) = done {
        #[cfg(debug_assertions)]
        eprintln!("{_e:?}");
    }
    LRESULT(0)
}
