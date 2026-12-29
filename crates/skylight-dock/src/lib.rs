//! A glass dock for Windows. It is a plugin that comes with Skylight, which starts
//! and ends it.

#![cfg(windows)]

mod ask;
mod bar;
mod behind;
mod below;
mod capsule;
mod catch;
mod clip;
mod config;
mod desk;
mod dock;
mod doing;
mod event;
mod fold;
mod glass;
mod group;
mod helper;
mod hide;
mod keys;
mod layout;
mod link;
mod lens;
mod look;
mod others;
mod often;
mod moments;
mod motion;
mod panel;
mod parts;
mod render;
mod scroll;
mod search;
mod shell;
mod slot;
mod stage;
mod status;
mod stretch;
mod fly;
mod thrift;
mod tongue;
mod tray;
mod voices;
mod wave;

use dock::{Dock, Timer};
use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{ABN_FULLSCREENAPP, ABN_POSCHANGED};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Compositor;

const WM_MOUSELEAVE: u32 = 0x02A3;
const FIND: i32 = 1;
/// Says that Ctrl is held while the wheel turns.
const MK_CONTROL: usize = 8;

thread_local! {
    static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) };
    /// Ends to be started again, as the screen or the graphics card is another one now.
    static AGAIN: Cell<bool> = const { Cell::new(false) };
}

/// Works with the dock. None while it is busy, which is when Windows calls back
/// in the middle of something.
pub fn with<T>(f: impl FnOnce(&mut Dock) -> Result<T>) -> Option<T> {
    DOCK.with(|d| {
        let mut d = d.try_borrow_mut().ok()?;
        match f(d.as_mut()?) {
            Ok(v) => Some(v),
            Err(e) => {
                note(&format!("{e:?}"));
                // The graphics card was reset, or changed its driver.
                if matches!(e.code().0 as u32, 0x887a_0005 | 0x887a_0007 | 0x8899_000c) {
                    again();
                }
                None
            }
        }
    })
}

/// For whoever looks for the cause of something. Kept short.
fn note(text: &str) {
    use std::io::Write;
    let path = config::home().join("log.txt");
    let fresh = path.metadata().is_ok_and(|m| m.len() > 64 << 10);
    let file = std::fs::OpenOptions::new().create(true).append(!fresh).write(true).truncate(fresh).open(path);
    let _ = file.and_then(|mut f| writeln!(f, "{text}"));
}

fn again() {
    AGAIN.set(true);
    unsafe { PostQuitMessage(0) };
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("helper") => helper::run(),
        Some("guard") => bar::wait(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0)),
        Some("restore") => bar::restore(),
        Some("beside") if args.len() > 1 => {
            stage::settle_on(&args[1]);
            link::start();
            begin();
        }
        #[cfg(debug_assertions)]
        Some("quit") => drop(stage::tell(stage::QUIT)),
        #[cfg(debug_assertions)]
        Some("fly") => fly_once(&args),
        // It is a part of Skylight, and does nothing by itself.
        _ if !link::called() && !stage::trying() => {}
        _ => {
            if link::called() {
                link::start();
            }
            begin();
        }
    }
}

fn begin() {
    if let Err(e) = run() {
        note(&format!("{e:?}"));
        bar::restore();
        std::process::exit(1);
    }
    if AGAIN.get() {
        std::process::exit(link::AGAIN);
    }
}

/// For looking at a flight by itself: the window, the middle of the icon, whether it
/// goes in, and how much slower.
#[cfg(debug_assertions)]
fn fly_once(args: &[String]) {
    let n = |i: usize| args.get(i).and_then(|a| a.parse::<f32>().ok()).unwrap_or(0.0);
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _ = stage::register(None, None);
    let (x, y) = (n(2) as i32, n(3) as i32);
    let icon = RECT { left: x - 33, top: y - 33, right: x + 33, bottom: y + 33 };
    note(&format!("fly {:?}", fly::go(HWND(n(1) as isize as _), icon, n(4) != 0.0, None, n(5).max(0.1))));
}

fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if !stage::find() {
            // That screen was taken away.
            return Ok(());
        }
        // Only one at a time. The one before is asked to end, which takes a moment.
        let one = CreateMutexW(None, false, &stage::named("SkylightDock"))?;
        if WaitForSingleObject(one, 0) == WAIT_TIMEOUT {
            stage::tell(stage::QUIT);
            if WaitForSingleObject(one, 5000) == WAIT_TIMEOUT {
                return Err(ERROR_BUSY.into());
            }
        }
        let _ = std::fs::create_dir_all(config::home());
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?;
        let _ = OleInitialize(None);
        let config = config::Config::load();
        if config.replace {
            let _ = bar::guard();
        }
        stage::register(Some(input), Some(panel))?;
        let windows = stage::Windows::create()?;
        let window = windows.input;
        event::wake(window);
        status::start();
        let c = Compositor::new()?;
        let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(windows.visual, true)?;
        let dock = Dock::new(windows, c, target)?;
        DOCK.set(Some(dock));
        let _ = RegisterShellHookWindow(window);
        for (from, to) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND), (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            SetWinEventHook(from, to, None, Some(happened), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        let _ = stage::beside() || RegisterHotKey(Some(window), FIND, MOD_CONTROL | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok();
        catch::listen(window);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with(|d| {
            d.end();
            Ok(())
        });
        DOCK.with(|d| drop(d.take()));
    }
    Ok(())
}

/// Hears when this window is moved or resized, and no longer about the one before.
fn follow(window: HWND) {
    thread_local!(static HOOK: Cell<HWINEVENTHOOK> = const { Cell::new(HWINEVENTHOOK(std::ptr::null_mut())) });
    unsafe {
        let old = HOOK.take();
        if !old.is_invalid() {
            let _ = UnhookWinEvent(old);
        }
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(window, Some(&mut pid));
        if thread != 0 {
            // Of the whole screen this would be a stream of news, as every pointer and
            // every cursor in a text counts too.
            HOOK.set(SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(happened), pid, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ));
        }
    }
}

unsafe extern "system" fn happened(_: HWINEVENTHOOK, what: u32, window: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == 0 && child == 0 && !window.is_invalid() {
        // Everything on the screen can hide itself. Only windows matter.
        let whole = unsafe { GetAncestor(window, GA_ROOT) } == window;
        if whole {
            with(|d| d.happened(what, window));
        }
    }
}

fn named(id: &'static OnceLock<u32>, name: windows::core::PCWSTR) -> u32 {
    *id.get_or_init(|| unsafe { RegisterWindowMessageW(name) })
}

/// Where a message happened, on the screen.
fn place(h: HWND, l: LPARAM) -> (i32, i32) {
    let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
    let _ = unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(h, &mut p) };
    stage::here((p.x, p.y))
}

/// For the dock and the status items. Only the first hears the news.
unsafe extern "system" fn input(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static HOOK: OnceLock<u32> = OnceLock::new();
    static TASKBAR: OnceLock<u32> = OnceLock::new();
    let side = unsafe {
        let mut name = [0u16; 32];
        let len = GetClassNameW(h, &mut name) as usize;
        stage::named("SkylightDockSide") == String::from_utf16_lossy(&name[..len])
    };
    match m {
        WM_MOUSEMOVE => {
            let at = place(h, l);
            with(|d| if side { d.over_side(at) } else { d.over_dock(at) });
        }
        WM_MOUSELEAVE => {
            with(|d| if side { d.left_side() } else { d.left() });
        }
        WM_LBUTTONDOWN => {
            if side {
                with(|d| d.click_side(place(h, l)));
            } else {
                unsafe { SetCapture(h) };
                with(|d| d.down(place(h, l)));
            }
        }
        WM_LBUTTONUP if !side => {
            with(|d| d.up());
            let _ = unsafe { ReleaseCapture() };
        }
        WM_MBUTTONUP if !side => {
            with(|d| d.middle(place(h, l)));
        }
        WM_RBUTTONUP => {
            with(|d| d.menu(place(h, l), side));
        }
        WM_MOUSEWHEEL if side => {
            with(|d| {
                d.wheel((w.0 >> 16) as i16 as f32 / 120.0);
                Ok(())
            });
        }
        WM_MOUSEWHEEL if w.0 & MK_CONTROL != 0 => {
            with(|d| d.wheel_size((w.0 >> 16) as i16 as f32 / 120.0));
        }
        WM_MOUSEWHEEL => {
            with(|d| d.wheel_app((w.0 >> 16) as i16 as f32 / 120.0));
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR if !side => {
            let how = with(|d| Ok(if d.on_end() { IDC_SIZEWE } else if d.on_grip() { IDC_SIZENS } else { IDC_ARROW }));
            unsafe { SetCursor(LoadCursorW(None, how.unwrap_or(IDC_ARROW)).ok()) };
            return LRESULT(1);
        }
        _ if side => return unsafe { DefWindowProcW(h, m, w, l) },
        WM_TIMER => {
            if let Some(t) = Timer::from(w.0) {
                with(|d| d.timer(t));
            }
        }
        event::NEWS => {
            for e in event::take() {
                with(|d| d.news(e));
            }
        }
        WM_HOTKEY => {
            with(|d| if w.0 as i32 == dock::ESCAPE { d.cancel_size() } else { d.search() });
        }
        stage::SHELL => {
            with(|d| match w.0 as u32 {
                ABN_FULLSCREENAPP => {
                    d.cover(l.0 != 0);
                    Ok(())
                }
                ABN_POSCHANGED => d.moved_bar(),
                _ => Ok(()),
            });
        }
        #[cfg(debug_assertions)]
        stage::POSED => {
            let at = (w.0 as i32, l.0 as i32);
            if let Ok(mut p) = stage::POSE.lock() {
                *p = Some(at);
            }
            with(|d| d.pose(at));
        }
        // The same for files: 1 holds what `DOCK_DROP` names there, and 2 lets go.
        #[cfg(debug_assertions)]
        stage::HAULED => {
            let file = std::env::var("DOCK_DROP").unwrap_or_default();
            with(|d| d.haul(stage::pointer(), std::path::Path::new(&file).is_dir()));
            if w.0 == 2 {
                with(|d| d.dropped(vec![file]));
            }
        }
        stage::QUIT | WM_CLOSE => unsafe { PostQuitMessage(0) },
        WM_ENDSESSION if w.0 != 0 => bar::restore(),
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            if with(|d| Ok(d.outgrown())) == Some(true) {
                again();
            } else {
                // Another screen may have come or gone.
                event::post(event::Event::Other);
            }
        }
        WM_SETTINGCHANGE => {
            with(|d| d.restyle());
        }
        WM_POWERBROADCAST => event::post(event::Event::Status),
        _ if m == named(&HOOK, w!("SHELLHOOK")) => {
            with(|d| d.shell(w.0 as u32, HWND(l.0 as _)));
        }
        _ if m == named(&TASKBAR, w!("TaskbarCreated")) => {
            with(|d| d.explorer());
        }
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    }
    LRESULT(0)
}

/// For what opens above the dock.
unsafe extern "system" fn panel(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // What goes back into the capsule is not in the way.
        WM_NCHITTEST if panel::quick::GONE.load(std::sync::atomic::Ordering::Relaxed) == h.0 as isize => return LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEMOVE => {
            with(|d| d.over_panel());
        }
        WM_MOUSELEAVE => {
            with(|d| d.left_panel());
        }
        WM_LBUTTONDOWN => {
            if with(|d| d.down_panel()) == Some(true) {
                unsafe { SetCapture(h) };
            }
        }
        WM_LBUTTONUP => {
            with(|d| d.click_panel(false));
            let _ = unsafe { ReleaseCapture() };
        }
        WM_MBUTTONUP => {
            with(|d| d.click_panel(true));
        }
        WM_RBUTTONUP => {
            with(|d| d.menu_panel());
        }
        WM_MOUSEWHEEL => {
            with(|d| d.wheel_panel((w.0 >> 16) as i16 as f32 / 120.0));
        }
        WM_CHAR => {
            static HALF: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            use std::sync::atomic::Ordering::Relaxed;
            // Some characters come in two halves.
            let unit = w.0 as u16;
            if (0xd800..0xdc00).contains(&unit) {
                HALF.store(unit as u32, Relaxed);
            } else {
                let pair = [HALF.swap(0, Relaxed) as u16, unit];
                let from = if pair[0] == 0 { 1 } else { 0 };
                for c in char::decode_utf16(pair[from..].iter().copied()).flatten() {
                    with(|d| d.typed(c));
                }
            }
        }
        WM_KEYDOWN => {
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            if with(|d| d.key(VIRTUAL_KEY(w.0 as u16), ctrl)) != Some(true) {
                return unsafe { DefWindowProcW(h, m, w, l) };
            }
        }
        WM_ACTIVATE if w.0 & 0xffff == 0 => {
            with(|d| {
                d.turned_away();
                Ok(())
            });
        }
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    }
    LRESULT(0)
}
