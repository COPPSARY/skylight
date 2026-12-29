//! A window that flies into its icon, or out of it. Windows shows strips of it, each
//! a little narrower than the one above, so no picture of the window is taken or
//! kept. It all runs in a thread that ends with the flight.

use crate::stage;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::{s, w, Interface, Result, HRESULT, PCSTR};
use windows::Foundation::Numerics::Matrix4x4;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::*;

const TIME: f32 = 360.0;
/// How long it waits if Windows already shows the window going down in its own way,
/// which is below it then.
const HELD: f32 = 70.0;
/// Each is a trapezoid, so that this many already look like a curve.
const STRIPS: i32 = 40;

/// The window that the strips are in, so that the glass can look past it.
static HERE: AtomicIsize = AtomicIsize::new(0);
/// Only one flies at a time.
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn window() -> HWND {
    HWND(HERE.load(Relaxed) as _)
}

type Rect = (f32, f32, f32, f32);

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Slow at both ends, for `t` from `a` to `b`.
fn soft(a: f32, b: f32, t: f32) -> f32 {
    let t = ((t - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far a window has come into its icon.
struct Bend {
    from: Rect,
    to: Rect,
    /// Its upper and lower edge now, and the height that it goes to.
    top: f32,
    bottom: f32,
    end: f32,
    t: f32,
}

impl Bend {
    /// The bottom gets there first, and pulls the rest after it.
    fn new(from: Rect, to: Rect, t: f32) -> Self {
        let end = (to.1 + to.3) / 2.0;
        Self { from, to, top: mix(from.1, end, soft(0.3, 1.0, t)), bottom: mix(from.3, end, soft(0.0, 0.62, t)), end, t }
    }

    /// Height, left and right of the line at `v`: 0 at the top of the window, and 1
    /// at its bottom.
    fn line(&self, v: f32) -> (f32, f32, f32) {
        let y = mix(self.top, self.bottom, v);
        // How far this height is on its way down to the icon.
        let near = soft(0.0, 0.5, self.t) * soft(self.from.1, self.end, y).max(soft(0.6, 1.0, self.t));
        (y, mix(self.from.0, self.to.0, near), mix(self.from.2, self.to.2, near))
    }
}

/// Puts a box of `w` by `h` between two lines, which can differ in length.
fn between(w: f32, h: f32, a: (f32, f32, f32), b: (f32, f32, f32)) -> Matrix4x4 {
    let k = (a.2 - a.1) / (b.2 - b.1).max(0.1);
    Matrix4x4 {
        m11: (a.2 - a.1) / w,
        m21: (k * b.1 - a.1) / h, m22: (k * b.0 - a.0) / h, m24: (k - 1.0) / h,
        m33: 1.0,
        m41: a.1, m42: a.0, m44: 1.0,
        ..Default::default()
    }
}

fn whole(r: RECT) -> Rect {
    (r.left as f32, r.top as f32, r.right as f32, r.bottom as f32)
}

/// Where a window is on the screen, or will be once it is no longer minimised. Needs
/// the size of its picture, which has no invisible edges.
fn place(window: HWND, size: SIZE) -> Option<RECT> {
    unsafe {
        let mut r = RECT::default();
        if !IsIconic(window).as_bool() {
            DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).ok()?;
            return Some(r);
        }
        let mut about = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(window, &mut about).ok()?;
        if about.flags.contains(WPF_RESTORETOMAXIMIZED) {
            let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut about).ok().ok()?;
            return Some(about.rcWork);
        }
        let r = about.rcNormalPosition;
        let side = ((r.right - r.left - size.cx) / 2).clamp(0, 40);
        Some(RECT { left: r.left + side, top: r.top, right: r.right - side, bottom: r.top + size.cy })
    }
}

/// Turns off how Windows itself shows this, for as long as it is held.
struct Still(ANIMATIONINFO);

impl Still {
    fn hold() -> Option<Self> {
        let size = size_of::<ANIMATIONINFO>() as u32;
        let mut was = ANIMATIONINFO { cbSize: size, iMinAnimate: 0 };
        unsafe { SystemParametersInfoW(SPI_GETANIMATION, size, Some(&mut was as *mut _ as _), Default::default()) }.ok()?;
        if was.iMinAnimate == 0 {
            return None;
        }
        Self::set(ANIMATIONINFO { iMinAnimate: 0, ..was });
        Some(Self(was))
    }

    fn set(mut to: ANIMATIONINFO) {
        let _ = unsafe { SystemParametersInfoW(SPI_SETANIMATION, to.cbSize, Some(&mut to as *mut _ as _), Default::default()) };
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        Self::set(self.0);
    }
}

/// A part of the root of what Windows shows, which stays as fresh as the window.
/// Windows has this for itself, so it may be gone one day.
type Share = unsafe extern "system" fn(
    HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut std::ffi::c_void, *mut Option<IDCompositionVisual2>, *mut isize,
) -> HRESULT;

fn share() -> Option<Share> {
    unsafe {
        let from = GetModuleHandleA(s!("dwmapi.dll")).ok()?;
        let found = GetProcAddress(from, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Share>(found))
    }
}

struct Strips {
    window: HWND,
    device: IDCompositionDesktopDevice,
    _target: Option<IDCompositionTarget>,
    root: IDCompositionVisual3,
    /// Each with where it starts in the window, how high it is there, and its id.
    all: Vec<(IDCompositionVisual3, i32, i32, isize)>,
    size: SIZE,
    /// Its top left corner.
    at: (i32, i32),
}

impl Strips {
    fn new(source: HWND) -> Result<Self> {
        let share = share().ok_or(E_NOTIMPL)?;
        let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE;
        unsafe {
            let device: IDCompositionDesktopDevice = DCompositionCreateDevice3(None)?;
            let root = device.CreateVisual()?.cast()?;
            let window = stage::make("SkylightDockFlight", w!(""), style)?;
            HERE.store(window.0 as isize, Relaxed);
            // From here on it is cleaned up if something fails.
            let mut me = Self { window, device, _target: None, root, all: vec![], size: SIZE::default(), at: (0, 0) };
            let target = me.device.CreateTargetForHwnd(window, true)?;
            target.SetRoot(&me.root)?;
            me._target = Some(target);
            let first = DwmRegisterThumbnail(window, source)?;
            let size = DwmQueryThumbnailSourceSize(first);
            let _ = DwmUnregisterThumbnail(first);
            me.size = size?;
            let n = STRIPS.min(me.size.cy.max(1));
            for i in 0..n {
                let (top, end) = (me.size.cy * i / n, me.size.cy * (i + 1) / n);
                let about = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                    rcDestination: RECT { left: 0, top: 0, right: me.size.cx, bottom: end - top },
                    rcSource: RECT { left: 0, top, right: me.size.cx, bottom: end },
                    fVisible: true.into(),
                    opacity: 255,
                    ..Default::default()
                };
                let (mut visual, mut id) = (None, 0);
                share(window, source, 2, &about, me.device.as_raw(), &mut visual, &mut id).ok()?;
                let holder: IDCompositionVisual3 = me.device.CreateVisual()?.cast()?;
                holder.AddVisual(visual.as_ref().ok_or(E_FAIL)?, true, None)?;
                me.root.AddVisual(&holder, true, None)?;
                me.all.push((holder, top, end - top, id));
            }
            Ok(me)
        }
    }

    /// Shows them, only where the flight goes. A window as large as the screen would
    /// count as something in full screen, and hide the dock.
    fn open(&mut self, a: RECT, b: RECT, below: Option<HWND>) -> Result<()> {
        let (w, h) = stage::screen();
        let (left, top) = (a.left.min(b.left).max(0), a.top.min(b.top).max(0));
        let (right, bottom) = (a.right.max(b.right).min(w), a.bottom.max(b.bottom).min(h - 2));
        self.at = (left, top);
        unsafe {
            let _ = SetPropW(self.window, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            let at = stage::global(RECT { left, top, right, bottom });
            SetWindowPos(self.window, below, at.left, at.top, right - left, bottom - top, SWP_NOACTIVATE | SWP_SHOWWINDOW)
        }
    }

    fn put(&self, from: Rect, to: Rect, t: f32) -> Result<()> {
        let (x, y) = (self.at.0 as f32, self.at.1 as f32);
        let bend = Bend::new((from.0 - x, from.1 - y, from.2 - x, from.3 - y), (to.0 - x, to.1 - y, to.2 - x, to.3 - y), t);
        let high = self.size.cy as f32;
        unsafe {
            for (one, top, h, _) in &self.all {
                let (v, w) = (*top as f32 / high, (top + h) as f32 / high);
                one.SetTransform2(&between(self.size.cx as f32, *h as f32, bend.line(v), bend.line(w)))?;
            }
            self.root.SetOpacity2(1.0 - soft(0.9, 1.0, t))?;
            self.device.Commit()
        }
    }
}

impl Drop for Strips {
    fn drop(&mut self) {
        HERE.store(0, Relaxed);
        unsafe {
            let _ = self.root.RemoveAllVisuals();
            let _ = self.device.Commit();
            for one in &self.all {
                let _ = DwmUnregisterThumbnail(one.3);
            }
            let _ = RemovePropW(self.window, w!("NonRudeHWND"));
            let _ = DestroyWindow(self.window);
        }
    }
}

fn frame() {
    let _ = unsafe { DwmFlush() };
}

/// Starts a flight that `done` follows. False if there is one already.
pub fn start(source: HWND, icon: RECT, into: bool, below: HWND, done: impl FnOnce() + Send + 'static) -> bool {
    if BUSY.swap(true, Relaxed) {
        return false;
    }
    let (source, below) = (source.0 as isize, below.0 as isize);
    std::thread::spawn(move || {
        let source = HWND(source as _);
        if go(source, icon, into, Some(HWND(below as _)), 1.0).is_err() {
            if into { crate::desk::lower(source) } else { crate::desk::show(source) }
        }
        BUSY.store(false, Relaxed);
        done();
    });
    true
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

/// Minimises a window into `icon`, or brings it back from there, and waits for it.
/// Tells how often it moved, and how long that took in all.
pub fn go(source: HWND, icon: RECT, into: bool, below: Option<HWND>, slow: f32) -> Result<(u32, Duration)> {
    let mut strips = Strips::new(source)?;
    let place = stage::local(place(source, strips.size).ok_or(E_FAIL)?);
    let (from, to) = (whole(place), whole(icon));
    strips.open(place, icon, below)?;
    let still = Still::hold();
    let there = || (0..60).any(|_| {
        let done = unsafe { IsIconic(source) }.as_bool() == into;
        if !done {
            std::thread::sleep(Duration::from_millis(3));
        }
        done
    });
    strips.put(from, to, if into { 0.0 } else { 1.0 })?;
    // It may already be on its way down.
    let late = into && unsafe { IsIconic(source) }.as_bool();
    if into && !late {
        frame();
        let _ = unsafe { ShowWindowAsync(source, SW_MINIMIZE) };
        there();
    }
    let begin = Instant::now();
    let (mut times, mut work) = (0, Duration::ZERO);
    loop {
        let gone = begin.elapsed().as_secs_f32() * 1000.0 - if late { HELD } else { 0.0 };
        let t = (gone / (TIME * slow)).clamp(0.0, 1.0);
        let now = Instant::now();
        strips.put(from, to, if into { t } else { 1.0 - t })?;
        (times, work) = (times + 1, work + now.elapsed());
        frame();
        if t >= 1.0 {
            break;
        }
    }
    if !into {
        crate::desk::show(source);
        there();
        // Until the window itself has been drawn below.
        (0..3).for_each(|_| frame());
    }
    drop(still);
    Ok((times, work))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: Rect = (200.0, 100.0, 1400.0, 1000.0);
    const TO: Rect = (900.0, 1500.0, 960.0, 1560.0);

    #[test]
    fn it_starts_as_the_window_and_ends_in_the_icon() {
        let a = Bend::new(FROM, TO, 0.0);
        assert_eq!((a.line(0.0), a.line(1.0)), ((100.0, 200.0, 1400.0), (1000.0, 200.0, 1400.0)));
        let b = Bend::new(FROM, TO, 1.0);
        assert_eq!((b.line(0.0), b.line(1.0)), ((1530.0, 900.0, 960.0), (1530.0, 900.0, 960.0)));
    }

    #[test]
    fn it_gets_narrower_further_down() {
        for t in 0..=50 {
            let b = Bend::new(FROM, TO, t as f32 / 50.0);
            let all: Vec<_> = (0..=40).map(|i| b.line(i as f32 / 40.0)).collect();
            assert!(all.windows(2).all(|p| p[1].0 >= p[0].0 && p[1].2 - p[1].1 <= p[0].2 - p[0].1 + 0.01));
        }
    }

    #[test]
    fn a_strip_reaches_from_line_to_line() {
        let (a, b) = ((50.0, 100.0, 900.0), (80.0, 140.0, 700.0));
        let m = between(1200.0, 20.0, a, b);
        let at = |x: f32, y: f32| {
            let w = x * m.m14 + y * m.m24 + m.m44;
            ((x * m.m11 + y * m.m21 + m.m41) / w, (x * m.m12 + y * m.m22 + m.m42) / w)
        };
        for ((x, y), to) in [((0.0, 0.0), (100.0, 50.0)), ((1200.0, 0.0), (900.0, 50.0)), ((0.0, 20.0), (140.0, 80.0)), ((1200.0, 20.0), (700.0, 80.0))] {
            let got = at(x, y);
            assert!((got.0 - to.0).abs() < 0.01 && (got.1 - to.1).abs() < 0.01, "{got:?} {to:?}");
        }
    }
}
