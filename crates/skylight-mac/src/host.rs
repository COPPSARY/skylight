//! AppKit windows, their events and the run loop. Everything here runs on the
//! main thread, except `post`.

use crate::cf::{CGPoint, CGRect, CGSize};
use crate::comp::{self, Handle};
use crate::layers::Screen;
use crate::win32::messaging::*;
use crate::win32::{HWND, LPARAM, POINT, RECT, WPARAM};
use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::NSString;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::OnceLock;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSRunLoopCommonModes: *const AnyObject;
    static NSAppearanceNameDarkAqua: *const AnyObject;
}
#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    fn CACurrentMediaTime() -> f64;
}
#[link(name = "CoreImage", kind = "framework")]
unsafe extern "C" {}

unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// What a window is for.
pub enum Role {
    /// Shows the island and lets every click through.
    Visual,
    /// Invisible, and takes the pointer and the keyboard.
    Input,
    /// An ordinary window of this size. Its title bar is clear and empty, and
    /// all of it belongs to the content.
    Titled(&'static str, f64, f64),
}

pub(crate) type Object = Retained<AnyObject>;

struct Window {
    id: usize,
    window: Object,
    view: Object,
    proc: WNDPROC,
    titled: bool,
    screen: Option<Screen>,
}

thread_local! {
    static WINDOWS: RefCell<Vec<Window>> = const { RefCell::new(Vec::new()) };
    static TIMERS: RefCell<HashMap<(usize, usize), Object>> = RefCell::default();
    /// What calls for frames while something moves: a display link, which keeps
    /// step with the screen, or a timer before macOS 14.
    static FRAMES: RefCell<Option<Object>> = const { RefCell::new(None) };
    /// When the frame before was for.
    static LAST: Cell<Option<f64>> = const { Cell::new(None) };
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    static LEAVE: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static QUIT: Cell<bool> = const { Cell::new(false) };
    static NATURAL: Cell<bool> = const { Cell::new(true) };
    static NEXT: Cell<usize> = const { Cell::new(1) };
    static DELEGATE: RefCell<Option<Object>> = const { RefCell::new(None) };
}

/// Sent to the input window when the user opens the app a second time.
static REOPEN: OnceLock<u32> = OnceLock::new();

fn id_of(window: HWND) -> usize {
    window.0 as usize
}

fn hwnd(id: usize) -> HWND {
    HWND(id as *mut c_void)
}

fn find<R>(f: impl Fn(&Window) -> bool, get: impl FnOnce(&Window) -> R) -> Option<R> {
    WINDOWS.with_borrow(|all| all.iter().find(|w| f(w)).map(get))
}

fn window_of(id: usize) -> Option<Object> {
    find(|w| w.id == id, |w| w.window.clone())
}

fn app() -> Object {
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}

/// Delivers a message now.
pub fn send(to: HWND, m: u32, w: WPARAM, l: LPARAM) {
    let proc = find(|x| x.id == id_of(to), |x| x.proc).flatten();
    if let Some(proc) = proc {
        // No borrow is held, as handling it may change windows.
        unsafe { proc(to, m, w, l) };
    }
}

struct Posted(usize, u32, usize, isize);

extern "C" fn deliver(context: *mut c_void) {
    let p = unsafe { Box::from_raw(context as *mut Posted) };
    send(hwnd(p.0), p.1, WPARAM(p.2), LPARAM(p.3));
}

/// Delivers a message on the main thread soon. May be called from any thread.
pub fn post(to: HWND, m: u32, w: WPARAM, l: LPARAM) {
    let posted = Box::into_raw(Box::new(Posted(id_of(to), m, w.0, l.0)));
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, posted.cast(), deliver) };
}

/// Sets what to tell the input window when the app is opened again.
pub fn on_reopen(message: u32) {
    let _ = REOPEN.set(message);
}

fn send_to_input(m: u32, w: WPARAM, l: LPARAM) {
    let input: Vec<usize> = WINDOWS.with_borrow(|all| all.iter().filter(|w| !w.titled && w.proc.is_some()).map(|w| w.id).collect());
    for id in input {
        send(hwnd(id), m, w, l);
    }
}

pub(crate) fn class_of(cell: &OnceLock<&'static AnyClass>, name: &std::ffi::CStr, parent: &AnyClass, add: impl FnOnce(&mut ClassBuilder)) -> &'static AnyClass {
    cell.get_or_init(|| {
        let mut builder = ClassBuilder::new(name, parent).expect("class name is free");
        add(&mut builder);
        builder.register()
    })
}

extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
    Bool::YES
}
extern "C-unwind" fn first(_: &AnyObject, _: Sel, _: *mut AnyObject) -> Bool {
    Bool::YES
}
extern "C-unwind" fn no(_: &AnyObject, _: Sel) -> Bool {
    Bool::NO
}

/// A window the island may place anywhere, over the menu bar too.
extern "C-unwind" fn stay(_: &AnyObject, _: Sel, frame: CGRect, _: *mut AnyObject) -> CGRect {
    frame
}

fn panel_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    class_of(&CLASS, c"SkylightPanel", class!(NSPanel), |b| unsafe {
        b.add_method(sel!(canBecomeKeyWindow), yes as extern "C-unwind" fn(_, _) -> _);
        b.add_method(sel!(canBecomeMainWindow), no as extern "C-unwind" fn(_, _) -> _);
        // The island never takes focus, and Liquid Glass is flat and grey in a
        // window that says it is not active. AppKit asks this privately, so
        // without that question the glass is only duller.
        b.add_method(sel!(_hasActiveAppearance), yes as extern "C-unwind" fn(_, _) -> _);
        b.add_method(
            sel!(constrainFrameRect:toScreen:),
            stay as extern "C-unwind" fn(_, _, _, _) -> _,
        );
    })
}

/// Which window this view or window belongs to.
fn owner(view: &AnyObject) -> Option<(usize, bool)> {
    let at = view as *const AnyObject;
    find(|w| Retained::as_ptr(&w.view) == at || Retained::as_ptr(&w.window) == at, |w| (w.id, w.titled))
}

/// Where in the view an event happened.
pub(crate) fn within(view: &AnyObject, event: &AnyObject) -> CGPoint {
    unsafe {
        let in_window: CGPoint = msg_send![event, locationInWindow];
        msg_send![view, convertPoint: in_window, fromView: std::ptr::null::<AnyObject>()]
    }
}

/// The view of a window with the event that is being handled, if that is of a
/// button held down.
pub(crate) fn pressed_view(window: HWND) -> Option<(Object, Object)> {
    let view = find(|w| w.id == id_of(window), |w| w.view.clone())?;
    let event: Option<Object> = unsafe { msg_send![&*app(), currentEvent] };
    let event = event?;
    let kind: usize = unsafe { msg_send![&*event, type] };
    // Pressed, and moved while pressed.
    matches!(kind, 1 | 6).then_some((view, event))
}

/// The pointer in the view, packed as a message carries it.
fn spot(view: &AnyObject, event: &AnyObject) -> LPARAM {
    let p = within(view, event);
    let (x, y) = (p.x.floor() as i16 as u16, p.y.floor() as i16 as u16);
    LPARAM(((y as u32) << 16 | x as u32) as isize)
}

fn mouse(view: &AnyObject, event: &AnyObject, m: u32) {
    if let Some((id, _)) = owner(view) {
        send(hwnd(id), m, WPARAM(0), spot(view, event));
    }
}

fn control_held(event: &AnyObject) -> bool {
    let flags: usize = unsafe { msg_send![event, modifierFlags] };
    flags & 1 << 18 != 0
}

extern "C-unwind" fn mouse_down(view: &AnyObject, _: Sel, event: &AnyObject) {
    if !control_held(event) {
        mouse(view, event, WM_LBUTTONDOWN);
    }
}
extern "C-unwind" fn mouse_up(view: &AnyObject, _: Sel, event: &AnyObject) {
    mouse(view, event, if control_held(event) { WM_RBUTTONUP } else { WM_LBUTTONUP });
}
extern "C-unwind" fn right_up(view: &AnyObject, _: Sel, event: &AnyObject) {
    mouse(view, event, WM_RBUTTONUP);
}
extern "C-unwind" fn mouse_moved(view: &AnyObject, _: Sel, event: &AnyObject) {
    // The window with the keyboard hands its view every move, also one made
    // far outside it, which would light up what is level with the pointer.
    let p = within(view, event);
    let bounds: CGRect = unsafe { msg_send![view, bounds] };
    if (0.0..=bounds.size.width).contains(&p.x) && (0.0..=bounds.size.height).contains(&p.y) {
        mouse(view, event, WM_MOUSEMOVE);
    }
}
/// A drag is followed wherever it goes, as a slider or a pull needs.
extern "C-unwind" fn mouse_dragged(view: &AnyObject, _: Sel, event: &AnyObject) {
    mouse(view, event, WM_MOUSEMOVE);
}
extern "C-unwind" fn ignore(_: &AnyObject, _: Sel, _: &AnyObject) {}

extern "C-unwind" fn scroll(view: &AnyObject, _: Sel, event: &AnyObject) {
    let Some((id, _)) = owner(view) else { return };
    let (precise, inverted, x, y, momentum): (bool, bool, f64, f64, usize) = unsafe {
        let precise: Bool = msg_send![event, hasPreciseScrollingDeltas];
        let inverted: Bool = msg_send![event, isDirectionInvertedFromDevice];
        (
            precise.as_bool(), inverted.as_bool(),
            msg_send![event, scrollingDeltaX], msg_send![event, scrollingDeltaY], msg_send![event, momentumPhase],
        )
    };
    NATURAL.set(inverted);
    let sideways = x.abs() > y.abs();
    // Sliding on after the fingers left must not move on to another card.
    if sideways && momentum != 0 {
        return;
    }
    // Sideways, Windows counts a move to the right as positive.
    let by = if sideways { -x } else { y };
    if by == 0.0 {
        return;
    }
    let mut delta = if precise {
        (by * 1.3).round().clamp(-30_000.0, 30_000.0) as i32
    } else {
        120 * by.signum() as i32
    };
    // A whole number of notches would be taken for a wheel.
    if precise && (delta == 0 || delta % 120 == 0) {
        delta += by.signum() as i32;
    }
    let message = if sideways { WM_MOUSEHWHEEL } else { WM_MOUSEWHEEL };
    let w = ((delta as i16 as u16 as usize) << 16, spot(view, event));
    send(hwnd(id), message, WPARAM(w.0), w.1);
}

/// The key's Windows number, for recording shortcuts.
fn virtual_key(code: u16, typed: &str) -> Option<usize> {
    const F_KEYS: [u16; 20] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90];
    Some(match code {
        53 => 0x1b,
        51 => 0x08,
        117 => 0x2e,
        49 => 0x20,
        36 | 76 => 0x0d,
        _ => match F_KEYS.iter().position(|k| *k == code) {
            Some(n) => 0x70 + n,
            None => {
                let c = latin(code).or_else(|| typed.chars().next())?.to_ascii_uppercase();
                c.is_ascii_alphanumeric().then_some(c as usize)?
            }
        },
    })
}

/// The letter or digit a key has on a US keyboard, so shortcuts stay in place
/// with any layout.
fn latin(code: u16) -> Option<char> {
    const KEYS: [(u16, char); 36] = [
        (0, 'A'), (11, 'B'), (8, 'C'), (2, 'D'), (14, 'E'), (3, 'F'), (5, 'G'), (4, 'H'), (34, 'I'), (38, 'J'),
        (40, 'K'), (37, 'L'), (46, 'M'), (45, 'N'), (31, 'O'), (35, 'P'), (12, 'Q'), (15, 'R'), (1, 'S'), (17, 'T'),
        (32, 'U'), (9, 'V'), (13, 'W'), (7, 'X'), (16, 'Y'), (6, 'Z'), (29, '0'), (18, '1'), (19, '2'), (20, '3'),
        (21, '4'), (23, '5'), (22, '6'), (26, '7'), (28, '8'), (25, '9'),
    ];
    KEYS.iter().find(|k| k.0 == code).map(|k| k.1)
}

/// What a key writes, in the units Windows would send.
fn units(code: u16, typed: &str, flags: usize) -> Vec<u16> {
    const SHIFT_CONTROL_OPTION_COMMAND: [usize; 4] = [1 << 17, 1 << 18, 1 << 19, 1 << 20];
    let [_, control, option, command] = SHIFT_CONTROL_OPTION_COMMAND.map(|m| flags & m != 0);
    match code {
        36 | 76 => vec![13],
        53 => vec![27],
        // With Option or Command, a word goes.
        51 => vec![if option || command || control { 127 } else { 8 }],
        _ if command || control => {
            match latin(code) {
                Some('V') => vec![22],
                Some('F') => vec![6],
                _ => vec![],
            }
        }
        // Arrows and function keys are in a range for private use.
        _ => typed.chars().filter(|c| !('\u{f700}'..='\u{f8ff}').contains(c) && !c.is_control())
            .flat_map(|c| c.encode_utf16(&mut [0; 2]).to_vec())
            .collect(),
    }
}

fn typed(view: &AnyObject, event: &AnyObject) -> bool {
    let Some((id, titled)) = owner(view) else { return false };
    let (code, flags, chars): (u16, usize, Option<Retained<NSString>>) = unsafe {
        (msg_send![event, keyCode], msg_send![event, modifierFlags], msg_send![event, characters])
    };
    let chars = chars.map(|c| c.to_string()).unwrap_or_default();
    if titled {
        // Command+W and Command+Q do what they do everywhere.
        if flags & 1 << 20 != 0 && latin(code) == Some('W') {
            send(hwnd(id), WM_CLOSE, WPARAM(0), LPARAM(0));
        } else if let Some(key) = virtual_key(code, &chars) {
            send(hwnd(id), WM_KEYDOWN, WPARAM(key), LPARAM(0));
        }
        // And what it writes, for a name being typed.
        for unit in units(code, &chars, flags) {
            send(hwnd(id), WM_CHAR, WPARAM(unit as usize), LPARAM(0));
        }
    } else {
        for unit in units(code, &chars, flags) {
            send(hwnd(id), WM_CHAR, WPARAM(unit as usize), LPARAM(0));
        }
    }
    true
}

extern "C-unwind" fn key_down(view: &AnyObject, _: Sel, event: &AnyObject) {
    typed(view, event);
}

/// Keys with Command come this way, as there is no menu to hold them.
extern "C-unwind" fn key_equivalent(view: &AnyObject, _: Sel, event: &AnyObject) -> Bool {
    let flags: usize = unsafe { msg_send![event, modifierFlags] };
    let mine: bool = unsafe {
        let window: Option<Object> = msg_send![view, window];
        window.is_some_and(|w| {
            let key: Bool = msg_send![&*w, isKeyWindow];
            key.as_bool()
        })
    };
    Bool::new(mine && flags & 1 << 20 != 0 && typed(view, event))
}

extern "C-unwind" fn track(view: &AnyObject, _: Sel) {
    unsafe {
        let old: Retained<AnyObject> = msg_send![view, trackingAreas];
        let count: usize = msg_send![&*old, count];
        for i in (0..count).rev() {
            let area: Object = msg_send![&*old, objectAtIndex: i];
            let _: () = msg_send![view, removeTrackingArea: &*area];
        }
        // Entered and left, moved, always, over what is visible, also dragged.
        let options: usize = 0x01 | 0x02 | 0x80 | 0x200 | 0x400;
        let area: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
        let area: Retained<AnyObject> = msg_send![
            area, initWithRect: CGRect::default(), options: options, owner: view,
            userInfo: std::ptr::null::<AnyObject>()
        ];
        let _: () = msg_send![view, addTrackingArea: &*area];
    }
}

fn view_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    class_of(&CLASS, c"SkylightView", class!(NSView), |b| unsafe {
        b.add_method(sel!(isFlipped), yes as extern "C-unwind" fn(_, _) -> _);
        b.add_method(sel!(acceptsFirstResponder), yes as extern "C-unwind" fn(_, _) -> _);
        b.add_method(sel!(needsPanelToBecomeKey), no as extern "C-unwind" fn(_, _) -> _);
        // A drag near the top is the view's own. The window is moved where the
        // view asks for it, and nowhere else.
        b.add_method(sel!(mouseDownCanMoveWindow), no as extern "C-unwind" fn(_, _) -> _);
        b.add_method(
            sel!(acceptsFirstMouse:),
            first as extern "C-unwind" fn(_, _, _) -> _,
        );
        b.add_method(sel!(mouseDown:), mouse_down as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(mouseUp:), mouse_up as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(rightMouseDown:), ignore as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(rightMouseUp:), right_up as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(mouseMoved:), mouse_moved as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(mouseEntered:), mouse_moved as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(mouseDragged:), mouse_dragged as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(mouseExited:), ignore as extern "C-unwind" fn(_, _, _));
        crate::dragging::teach(b);
        b.add_method(sel!(scrollWheel:), scroll as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(keyDown:), key_down as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(performKeyEquivalent:), key_equivalent as extern "C-unwind" fn(_, _, _) -> _);
        b.add_method(sel!(updateTrackingAreas), track as extern "C-unwind" fn(_, _));
    })
}

extern "C-unwind" fn should_close(_: &AnyObject, _: Sel, window: &AnyObject) -> Bool {
    if let Some((id, _)) = owner(window) {
        send(hwnd(id), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    // The app destroys it itself.
    Bool::NO
}

extern "C-unwind" fn resigned(_: &AnyObject, _: Sel, note: &AnyObject) {
    let window: Option<Object> = unsafe { msg_send![note, object] };
    let Some((id, titled)) = window.and_then(|w| owner(&w)) else { return };
    // Later, as this can happen in the middle of handling something.
    let message = if titled { WM_ACTIVATE } else { WM_KILLFOCUS };
    post(hwnd(id), message, WPARAM(0), LPARAM(0));
}

extern "C-unwind" fn became(_: &AnyObject, _: Sel, note: &AnyObject) {
    let window: Option<Object> = unsafe { msg_send![note, object] };
    if let Some((id, true)) = window.and_then(|w| owner(&w)) {
        post(hwnd(id), WM_ACTIVATE, WPARAM(1), LPARAM(0));
    }
}

extern "C-unwind" fn reopen(_: &AnyObject, _: Sel, _: &AnyObject, _: Bool) -> Bool {
    if let Some(message) = REOPEN.get() {
        send_to_input(*message, WPARAM(0), LPARAM(0));
    }
    Bool::NO
}

extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: &AnyObject) -> isize {
    // Leave through the app's own way out, so it can tidy up.
    send_to_input(WM_CLOSE, WPARAM(0), LPARAM(0));
    0
}

extern "C-unwind" fn screens_changed(_: &AnyObject, _: Sel, _: &AnyObject) {
    send_to_input(WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0));
}

fn delegate() -> Object {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    let class = class_of(&CLASS, c"SkylightDelegate", class!(NSObject), |b| unsafe {
        b.add_method(sel!(windowShouldClose:), should_close as extern "C-unwind" fn(_, _, _) -> _);
        b.add_method(sel!(windowDidResignKey:), resigned as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(windowDidBecomeKey:), became as extern "C-unwind" fn(_, _, _));
        b.add_method(
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            reopen as extern "C-unwind" fn(_, _, _, _) -> _,
        );
        b.add_method(sel!(applicationShouldTerminate:), should_terminate as extern "C-unwind" fn(_, _, _) -> _);
        b.add_method(sel!(applicationDidChangeScreenParameters:), screens_changed as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(skylightFrame:), screen_frame as extern "C-unwind" fn(_, _, _));
    });
    DELEGATE.with_borrow_mut(|d| {
        d.get_or_insert_with(|| {
            let made: Object = unsafe { msg_send![class, new] };
            let app = app();
            // Without a Dock icon or a menu bar of its own.
            unsafe {
                let _: Bool = msg_send![&*app, setActivationPolicy: 1isize];
                let _: () = msg_send![&*app, setDelegate: &*made];
            }
            made
        })
        .clone()
    })
}

fn clear_color() -> Object {
    unsafe { msg_send![class!(NSColor), clearColor] }
}

/// Whether the glass here is Apple's Liquid Glass, as it is from macOS 26.
pub fn liquid_glass() -> bool {
    AnyClass::get(c"NSGlassEffectView").is_some()
}

/// Makes a hidden window.
pub fn create(role: Role, proc: WNDPROC) -> HWND {
    let delegate = delegate();
    let id = NEXT.get();
    NEXT.set(id + 1);
    let titled = matches!(role, Role::Titled(..));
    let size = match role {
        Role::Titled(_, w, h) => CGSize { width: w, height: h },
        _ => CGSize { width: 1.0, height: 1.0 },
    };
    let frame = CGRect { origin: CGPoint::default(), size };
    // Titled, closable and small, or a borderless panel that does not activate.
    let style: usize = if titled { 1 | 2 | 4 | 1 << 15 } else { 1 << 7 };
    let (window, view): (Object, Object) = unsafe {
        let class = if titled { class!(NSWindow) } else { panel_class() };
        let window: Allocated<AnyObject> = msg_send![class, alloc];
        let window: Option<Object> = msg_send![
            window, initWithContentRect: frame, styleMask: style, backing: 2usize, defer: Bool::NO
        ];
        let window = window.expect("a window");
        let view: Allocated<AnyObject> = msg_send![view_class(), alloc];
        let view: Option<Object> = msg_send![view, initWithFrame: frame];
        let view = view.expect("a view");
        let _: () = msg_send![&*window, setReleasedWhenClosed: Bool::NO];
        let _: () = msg_send![&*window, setAcceptsMouseMovedEvents: Bool::YES];
        let _: () = msg_send![&*window, setDelegate: &*delegate];
        (window, view)
    };
    unsafe {
        match role {
            Role::Titled(title, ..) => {
                let _: () = msg_send![&*window, setTitle: &*NSString::from_str(title)];
                let dark: Option<Object> = msg_send![class!(NSAppearance), appearanceNamed: NSAppearanceNameDarkAqua];
                let _: () = msg_send![&*window, setAppearance: dark.as_deref()];
                let _: () = msg_send![&*window, setTitlebarAppearsTransparent: Bool::YES];
                let _: () = msg_send![&*window, setTitleVisibility: 1isize];
                let _: () = msg_send![&*window, setOpaque: Bool::NO];
                let _: () = msg_send![&*window, setBackgroundColor: &*clear_color()];
                // The settings have a button of their own for this.
                for which in 0..3usize {
                    let button: Option<Object> = msg_send![&*window, standardWindowButton: which];
                    if let Some(button) = button {
                        let _: () = msg_send![&*button, setHidden: Bool::YES];
                    }
                }
            }
            Role::Visual | Role::Input => {
                // What is on the island is white, so the system's glass behind
                // it must not turn light with the rest of the Mac.
                let dark: Option<Object> = msg_send![class!(NSAppearance), appearanceNamed: NSAppearanceNameDarkAqua];
                let _: () = msg_send![&*window, setAppearance: dark.as_deref()];
                let _: () = msg_send![&*window, setOpaque: Bool::NO];
                let _: () = msg_send![&*window, setBackgroundColor: &*clear_color()];
                let _: () = msg_send![&*window, setHasShadow: Bool::NO];
                // Above the menu bar, on every desktop and over fullscreen apps.
                let _: () = msg_send![&*window, setLevel: 26isize];
                let _: () = msg_send![&*window, setCollectionBehavior: (1usize | 1 << 4 | 1 << 6 | 1 << 8)];
                let _: () = msg_send![&*window, setHidesOnDeactivate: Bool::NO];
                let _: () = msg_send![&*window, setAnimationBehavior: 2isize];
                // Said out loud either way: left alone, clear areas let
                // clicks through.
                let through = Bool::new(matches!(role, Role::Visual));
                let _: () = msg_send![&*window, setIgnoresMouseEvents: through];
                // A click leaves the keyboard with the app the user is in, as
                // on Windows. Writing asks for it.
                let _: () = msg_send![&*window, setBecomesKeyOnlyIfNeeded: Bool::YES];
            }
        }
        draw_in_srgb(&window);
        let _: () = msg_send![&*window, setContentView: &*view];
        let _: Bool = msg_send![&*window, makeFirstResponder: &*view];
    }
    let entry = Window { id, window, view, proc, titled, screen: None };
    WINDOWS.with_borrow_mut(|all| all.push(entry));
    hwnd(id)
}

pub fn destroy(window: HWND) {
    let gone = WINDOWS.with_borrow_mut(|all| {
        let at = all.iter().position(|w| w.id == id_of(window))?;
        Some(all.remove(at))
    });
    if let Some(gone) = gone {
        unsafe {
            let _: () = msg_send![&*gone.window, setDelegate: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&*gone.window, close];
        }
    }
}

/// The height of the main screen, from which Cocoa counts upward.
/// Height of the main screen, from whose top the app counts.
fn height() -> f64 {
    unsafe {
        let all: Object = msg_send![class!(NSScreen), screens];
        let first: Option<Object> = msg_send![&*all, firstObject];
        first.map_or(900.0, |s| {
            let frame: CGRect = msg_send![&*s, frame];
            frame.size.height
        })
    }
}

/// The display the island is on, or 0 for the main one.
static ON: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Each screen with its name and display number. The main one is first.
fn named() -> Vec<(Object, String, u32)> {
    unsafe {
        let all: Object = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![&*all, count];
        let mut found: Vec<(Object, String, u32)> = Vec::new();
        for i in 0..count {
            let screen: Object = msg_send![&*all, objectAtIndex: i];
            let name: Retained<NSString> = msg_send![&*screen, localizedName];
            let about: Object = msg_send![&*screen, deviceDescription];
            let key = NSString::from_str("NSScreenNumber");
            let number: Option<Object> = msg_send![&*about, objectForKey: &*key];
            let number: u32 = number.map_or(0, |n| msg_send![&*n, unsignedIntValue]);
            let mut name = name.to_string();
            // Two of the same model.
            let same = found.iter().filter(|f| f.1 == name || f.1.starts_with(&format!("{name} #"))).count();
            if same > 0 {
                name = format!("{name} #{}", same + 1);
            }
            found.push((screen, name, number));
        }
        found
    }
}

/// Puts the island on the screen of this name, or on the main one.
pub fn use_screen(name: &str) {
    let number = named().into_iter().find(|s| s.1 == name).map_or(0, |s| s.2);
    ON.store(number, std::sync::atomic::Ordering::Relaxed);
}

/// The names of all screens and what is known of each. The first is the main one.
pub fn screens() -> Vec<(String, Display)> {
    named().into_iter().map(|(s, name, _)| (name, unsafe { about(&s) })).collect()
}

#[derive(Clone, Copy, Debug)]
pub struct Display {
    /// Top left corner, from that of the main screen.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Height of the menu bar, or of the camera housing where there is one.
    pub top: f64,
    /// Where the Dock or the edge ends the usable area, from the top.
    pub bottom: f64,
    /// True where the camera sits in a notch.
    pub notched: bool,
    /// Width and height of that notch, or zero.
    pub camera: (f64, f64),
    pub scale: f64,
}

/// The screen of the island.
pub fn screen() -> Display {
    let on = ON.load(std::sync::atomic::Ordering::Relaxed);
    let mut all = named();
    let at = all.iter().position(|s| s.2 == on).unwrap_or(0);
    if at >= all.len() {
        return Display {
            x: 0.0, y: 0.0, width: 1440.0, height: 900.0, top: 24.0, bottom: 900.0,
            notched: false, camera: (0.0, 0.0), scale: 2.0,
        };
    }
    unsafe { about(&all.swap_remove(at).0) }
}

unsafe fn about(screen: &AnyObject) -> Display {
    let main = height();
    unsafe {
        let frame: CGRect = msg_send![screen, frame];
        let visible: CGRect = msg_send![screen, visibleFrame];
        let scale: f64 = msg_send![screen, backingScaleFactor];
        let safe: Insets = msg_send![screen, safeAreaInsets];
        let menu = (frame.origin.y + frame.size.height) - (visible.origin.y + visible.size.height);
        Display {
            x: frame.origin.x,
            y: main - frame.origin.y - frame.size.height,
            width: frame.size.width,
            height: frame.size.height,
            top: menu.max(safe.top),
            bottom: frame.origin.y + frame.size.height - visible.origin.y,
            notched: safe.top > 0.0,
            camera: if safe.top > 0.0 { (camera_width(screen, frame.size.width), safe.top) } else { (0.0, 0.0) },
            scale,
        }
    }
}

/// What the menu bar leaves free on each side of the camera tells how wide
/// the notch is, which differs between models and screen resolutions.
unsafe fn camera_width(screen: &AnyObject, width: f64) -> f64 {
    let (left, right): (CGRect, CGRect) =
        unsafe { (msg_send![screen, auxiliaryTopLeftArea], msg_send![screen, auxiliaryTopRightArea]) };
    let between = width - left.size.width - right.size.width;
    // A sensible guess, should the system not say.
    if left.size.width > 0.0 && between > 0.0 { between } else { 200.0 }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Insets {
    top: f64,
    left: f64,
    bottom: f64,
    right: f64,
}

unsafe impl objc2::Encode for Insets {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
        "NSEdgeInsets",
        &[objc2::Encoding::Double, objc2::Encoding::Double, objc2::Encoding::Double, objc2::Encoding::Double],
    );
}

pub fn set_frame(window: HWND, to: RECT) {
    let Some(window) = window_of(id_of(window)) else { return };
    let (w, h) = ((to.right - to.left).max(1) as f64, (to.bottom - to.top).max(1) as f64);
    let frame = crate::cf::rect(to.left as f64, height() - to.top as f64 - h, w, h);
    unsafe {
        let _: () = msg_send![&*window, setFrame: frame, display: Bool::NO];
    }
    wake();
}

/// Moves a window along with the pointer until the button is let go. Only while
/// it is being pressed.
pub fn drag(window: HWND) {
    let Some(window) = window_of(id_of(window)) else { return };
    unsafe {
        let app: Object = msg_send![class!(NSApplication), sharedApplication];
        let event: Option<Object> = msg_send![&*app, currentEvent];
        if let Some(event) = event {
            let _: () = msg_send![&*window, performWindowDragWithEvent: &*event];
        }
    }
}

/// Changes what a titled window is called.
pub fn set_title(window: HWND, title: &str) {
    let Some(window) = window_of(id_of(window)) else { return };
    unsafe {
        let _: () = msg_send![&*window, setTitle: &*NSString::from_str(title)];
    }
}

/// Puts a titled window in the middle, a little low so the island stays in
/// view.
pub fn center(window: HWND) {
    let Some(window) = window_of(id_of(window)) else { return };
    let display = screen();
    unsafe {
        let frame: CGRect = msg_send![&*window, frame];
        let x = (display.width - frame.size.width) / 2.0;
        let y = (display.height - frame.size.height) / 3.0;
        let _: () = msg_send![&*window, setFrameOrigin: CGPoint { x, y: y.max(0.0) }];
    }
}

pub fn frame(window: HWND) -> Option<RECT> {
    let window = window_of(id_of(window))?;
    let f: CGRect = unsafe { msg_send![&*window, frame] };
    let top = height() - f.origin.y - f.size.height;
    Some(RECT {
        left: f.origin.x.round() as i32,
        top: top.round() as i32,
        right: (f.origin.x + f.size.width).round() as i32,
        bottom: (top + f.size.height).round() as i32,
    })
}

pub fn show(window: HWND, on: bool) {
    let Some(window) = window_of(id_of(window)) else { return };
    unsafe {
        if on {
            let _: () = msg_send![&*window, orderFrontRegardless];
        } else {
            let _: () = msg_send![&*window, orderOut: std::ptr::null::<AnyObject>()];
        }
    }
    wake();
}

pub fn visible(window: HWND) -> bool {
    window_of(id_of(window)).is_some_and(|w| {
        let on: Bool = unsafe { msg_send![&*w, isVisible] };
        on.as_bool()
    })
}

/// Leaves a window out of screenshots and screen sharing.
pub fn private(window: HWND, on: bool) {
    if let Some(window) = window_of(id_of(window)) {
        unsafe {
            let _: () = msg_send![&*window, setSharingType: if on { 0usize } else { 1usize }];
        }
    }
}

/// Gives a window the keyboard.
pub fn focus(window: HWND) {
    let Some((window, titled)) = find(|w| w.id == id_of(window), |w| (w.window.clone(), w.titled)) else {
        // Not one of ours: the app the user was in gets the keyboard back.
        unsafe {
            let app = app();
            let _: () = msg_send![&*app, deactivate];
            // A panel holds the keyboard without the app being in front, and
            // only leaving the screen for a moment lets go of it.
            let key: Option<Object> = msg_send![&*app, keyWindow];
            if let Some(key) = key.filter(|k| owner(k).is_some_and(|(_, titled)| !titled)) {
                let _: () = msg_send![&*key, orderOut: std::ptr::null::<AnyObject>()];
                let _: () = msg_send![&*key, orderFrontRegardless];
            }
        }
        return;
    };
    unsafe {
        if titled {
            let app = app();
            let _: () = msg_send![&*app, activateIgnoringOtherApps: Bool::YES];
            let _: () = msg_send![&*window, deminiaturize: std::ptr::null::<AnyObject>()];
        }
        let _: () = msg_send![&*window, makeKeyAndOrderFront: std::ptr::null::<AnyObject>()];
    }
}

/// The window of this app that has the keyboard, or one that stands for
/// whatever else has it.
pub fn key_window() -> HWND {
    let key: Option<Object> = unsafe {
        let app = app();
        msg_send![&*app, keyWindow]
    };
    let mine = key.and_then(|k| owner(&k));
    mine.map_or(hwnd(usize::MAX), |(id, _)| hwnd(id))
}

/// True while the user works in a window of this app.
pub fn in_front() -> bool {
    let app = app();
    let active: Bool = unsafe { msg_send![&*app, isActive] };
    active.as_bool()
}

pub fn pointer() -> POINT {
    let at: CGPoint = unsafe { msg_send![class!(NSEvent), mouseLocation] };
    POINT { x: at.x.floor() as i32, y: (height() - at.y).floor() as i32 }
}

/// True while the key with this Windows number, or the left button, is held.
pub fn held(key: u16) -> bool {
    if key == 1 {
        let buttons: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        return buttons & 1 != 0;
    }
    let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
    let bit = match key {
        0x10 => 1 << 17,
        0x11 => 1 << 18,
        0x12 => 1 << 19,
        0x5b => 1 << 20,
        _ => return false,
    };
    flags & bit != 0
}

pub fn natural_scrolling() -> bool {
    NATURAL.get()
}

pub fn reduce_motion() -> bool {
    unsafe {
        let workspace: Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let on: Bool = msg_send![&*workspace, accessibilityDisplayShouldReduceMotion];
        on.as_bool()
    }
}

/// Pictures are drawn in sRGB. Saying the window is too leaves matching them
/// to the screen to the graphics chip; else every new picture is converted on
/// the processor first.
unsafe fn draw_in_srgb(window: &AnyObject) {
    unsafe {
        let srgb: Object = msg_send![class!(NSColorSpace), sRGBColorSpace];
        let _: () = msg_send![window, setColorSpace: &*srgb];
    }
}

/// Calls `notice` on the main thread when the user moves to another desktop or
/// app, which is when an app may have filled the screen.
pub fn on_space_change(notice: impl Fn() + 'static) {
    let block = RcBlock::new(move |_: *mut AnyObject| notice());
    unsafe {
        let workspace: Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let center: Object = msg_send![&*workspace, notificationCenter];
        for name in ["NSWorkspaceActiveSpaceDidChangeNotification", "NSWorkspaceDidActivateApplicationNotification"] {
            // Kept for as long as the program runs.
            let observer: Object = msg_send![
                &*center,
                addObserverForName: &*NSString::from_str(name),
                object: std::ptr::null::<AnyObject>(),
                queue: std::ptr::null::<AnyObject>(),
                usingBlock: &*block
            ];
            std::mem::forget(observer);
        }
    }
}

/// Calls `notice` on the main thread when the screen goes dark or comes back,
/// with whether it is dark, and when the Mac is locked or unlocked, with
/// `true` first.
pub fn on_sight_change(notice: impl Fn(bool, bool) + 'static) {
    let notice = std::rc::Rc::new(notice);
    unsafe {
        let workspace: Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let screens: Object = msg_send![&*workspace, notificationCenter];
        let lock: Object = msg_send![class!(NSDistributedNotificationCenter), defaultCenter];
        for (center, name, locking, on) in [
            (&screens, "NSWorkspaceScreensDidSleepNotification", false, true),
            (&screens, "NSWorkspaceScreensDidWakeNotification", false, false),
            (&lock, "com.apple.screenIsLocked", true, true),
            (&lock, "com.apple.screenIsUnlocked", true, false),
        ] {
            let notice = notice.clone();
            let block = RcBlock::new(move |_: *mut AnyObject| notice(locking, on));
            // Kept for as long as the program runs.
            let observer: Object = msg_send![
                &**center,
                addObserverForName: &*NSString::from_str(name),
                object: std::ptr::null::<AnyObject>(),
                queue: std::ptr::null::<AnyObject>(),
                usingBlock: &*block
            ];
            std::mem::forget(observer);
        }
    }
}

/// Calls `work` every `seconds`, also while a menu or a slider is held.
fn repeat(seconds: f64, work: impl Fn() + 'static) -> Object {
    let block = RcBlock::new(move |_: *mut AnyObject| work());
    unsafe {
        let timer: Object =
            msg_send![class!(NSTimer), timerWithTimeInterval: seconds, repeats: Bool::YES, block: &*block];
        // Leeway lets macOS wake once for several timers.
        let _: () = msg_send![&*timer, setTolerance: seconds * 0.1];
        let run: Object = msg_send![class!(NSRunLoop), mainRunLoop];
        let _: () = msg_send![&*run, addTimer: &*timer, forMode: NSRunLoopCommonModes];
        timer
    }
}

fn stop(timer: &Object) {
    unsafe {
        let _: () = msg_send![&**timer, invalidate];
    }
}

pub fn set_timer(window: HWND, id: usize, ms: u32) {
    let key = (id_of(window), id);
    let timer = repeat(ms as f64 / 1000.0, move || send(hwnd(key.0), WM_TIMER, WPARAM(key.1), LPARAM(0)));
    if let Some(old) = TIMERS.with_borrow_mut(|t| t.insert(key, timer)) {
        stop(&old);
    }
}

pub fn kill_timer(window: HWND, id: usize) {
    if let Some(old) = TIMERS.with_borrow_mut(|t| t.remove(&(id_of(window), id))) {
        stop(&old);
    }
}

const LEAVE_TIMER: usize = usize::MAX;

/// Watches for the pointer to leave. Events alone miss a window that moves or
/// shrinks away from under a pointer that rests.
pub fn track_leave(window: HWND) {
    let id = id_of(window);
    LEAVE.with_borrow_mut(|all| {
        if !all.contains(&id) {
            all.push(id);
        }
    });
    let key = (0, LEAVE_TIMER);
    if TIMERS.with_borrow(|t| t.contains_key(&key)) {
        return;
    }
    let timer = repeat(0.05, look_for_leaving);
    TIMERS.with_borrow_mut(|t| t.insert(key, timer));
}

fn look_for_leaving() {
    // A drag holds on to its window.
    if held(1) {
        return;
    }
    let at = pointer();
    let gone: Vec<usize> = LEAVE.with_borrow(|all| {
        all.iter()
            .copied()
            .filter(|id| {
                let inside = frame(hwnd(*id))
                    .is_some_and(|r| at.x >= r.left && at.x < r.right && at.y >= r.top && at.y < r.bottom);
                !inside || !visible(hwnd(*id))
            })
            .collect()
    });
    LEAVE.with_borrow_mut(|all| all.retain(|id| !gone.contains(id)));
    if LEAVE.with_borrow(Vec::is_empty) {
        kill_timer(HWND::default(), LEAVE_TIMER);
    }
    for id in gone {
        send(hwnd(id), WM_MOUSELEAVE, WPARAM(0), LPARAM(0));
    }
}

/// Shows a tree of visuals in a window, or nothing.
pub fn set_root(window: HWND, root: Option<Handle>) {
    let id = id_of(window);
    let Some((view, titled)) = find(|w| w.id == id, |w| (w.view.clone(), w.titled)) else { return };
    let screen = root.map(|root| Screen::new(&view, root, titled));
    let old = WINDOWS.with_borrow_mut(|all| {
        let window = all.iter_mut().find(|w| w.id == id)?;
        std::mem::replace(&mut window.screen, screen)
    });
    if let Some(old) = old {
        old.remove();
    }
    wake();
}

/// Something changed, so draw again soon.
pub fn wake() {
    DIRTY.set(true);
    // Tests change visuals off the main thread and draw nothing.
    if cfg!(test) || FRAMES.with_borrow(Option::is_some) {
        return;
    }
    LAST.set(None);
    start_frames();
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrameRate {
    minimum: f32,
    maximum: f32,
    preferred: f32,
}

unsafe impl objc2::Encode for FrameRate {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
        "CAFrameRateRange",
        &[objc2::Encoding::Float, objc2::Encoding::Float, objc2::Encoding::Float],
    );
}

/// A link to the refresh of the main screen, which macOS 14 and later give.
fn screen_link() -> Option<Object> {
    let target = delegate();
    unsafe {
        let on = ON.load(std::sync::atomic::Ordering::Relaxed);
        let mut all = named();
        let at = all.iter().position(|s| s.2 == on).unwrap_or(0);
        if at >= all.len() {
            return None;
        }
        let screen = all.swap_remove(at).0;
        let can: Bool = msg_send![&*screen, respondsToSelector: sel!(displayLinkWithTarget:selector:)];
        if !can.as_bool() {
            return None;
        }
        let link: Option<Object> =
            msg_send![&*screen, displayLinkWithTarget: &*target, selector: sel!(skylightFrame:)];
        let link = link?;
        let run: Object = msg_send![class!(NSRunLoop), mainRunLoop];
        let _: () = msg_send![&*link, addToRunLoop: &*run, forMode: NSRunLoopCommonModes];
        Some(link)
    }
}

/// Starts calling for frames, as often as the screen can show them.
fn start_frames() {
    FRAMES.with_borrow_mut(|frames| {
        *frames = Some(match screen_link() {
            Some(link) => {
                // A screen with a varying rate needs some room to choose from.
                let range = FrameRate { minimum: 80.0, maximum: 120.0, preferred: 120.0 };
                unsafe {
                    let _: () = msg_send![&*link, setPreferredFrameRateRange: range];
                }
                link
            }
            None => repeat(1.0 / 120.0, || frame_tick(unsafe { CACurrentMediaTime() })),
        });
    });
}

extern "C-unwind" fn screen_frame(_: &AnyObject, _: Sel, link: &AnyObject) {
    // When the frame made now will be seen, so motion is even.
    frame_tick(unsafe { msg_send![link, targetTimestamp] });
}

/// Moves everything to where it is at `at`, in seconds, and draws it.
fn frame_tick(at: f64) {
    let dt = LAST.replace(Some(at)).map_or(1.0 / 120.0, |was| (at - was) as f32).clamp(0.0, 0.05);
    let edited = DIRTY.replace(false);
    let (moving, changed) = comp::advance(dt);
    // Handing Core Animation the same tree again is most of the work of a frame.
    if edited || changed {
        comp::settle();
        draw();
    }
    if !moving && !DIRTY.get() {
        if let Some(clock) = FRAMES.with_borrow_mut(Option::take) {
            stop(&clock);
        }
    }
}

/// Brings every window up to date with its visuals.
pub fn draw() {
    let scale = screen().scale;
    WINDOWS.with_borrow_mut(|all| {
        for window in all.iter_mut() {
            if let Some(screen) = &mut window.screen {
                screen.sync(scale);
            }
        }
    });
}

/// Tells the input window that the user started the app again. May be called
/// from any thread.
pub fn reopened() {
    extern "C" fn open(_: *mut c_void) {
        if let Some(message) = REOPEN.get() {
            send_to_input(*message, WPARAM(0), LPARAM(0));
        }
    }
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), open) };
}

/// Text on the clipboard.
pub fn clipboard() -> Option<String> {
    unsafe {
        let board: Object = msg_send![class!(NSPasteboard), generalPasteboard];
        let kind = NSString::from_str("public.utf8-plain-text");
        let text: Option<Retained<NSString>> = msg_send![&*board, stringForType: &*kind];
        text.map(|t| t.to_string())
    }
}

/// Puts text on the clipboard.
pub fn copy(text: &str) {
    unsafe {
        let board: Object = msg_send![class!(NSPasteboard), generalPasteboard];
        let kind = NSString::from_str("public.utf8-plain-text");
        let text = NSString::from_str(text);
        let _: isize = msg_send![&*board, clearContents];
        let _: Bool = msg_send![&*board, setString: &*text, forType: &*kind];
    }
}

/// The island's screen in points, from the top left of the main one. May be called from any thread.
pub fn main_bounds() -> RECT {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> CGRect;
    }
    let on = ON.load(std::sync::atomic::Ordering::Relaxed);
    let r = unsafe { CGDisplayBounds(if on == 0 { CGMainDisplayID() } else { on }) };
    let (left, top) = (r.origin.x as i32, r.origin.y as i32);
    RECT { left, top, right: left + r.size.width as i32, bottom: top + r.size.height as i32 }
}

/// Pixels in a point of the main screen. May be called from any thread.
pub fn backing() -> f64 {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayCopyDisplayMode(display: u32) -> *const c_void;
        fn CGDisplayModeGetWidth(mode: *const c_void) -> usize;
        fn CGDisplayModeGetPixelWidth(mode: *const c_void) -> usize;
        fn CGDisplayModeRelease(mode: *const c_void);
    }
    unsafe {
        let mode = CGDisplayCopyDisplayMode(CGMainDisplayID());
        if mode.is_null() {
            return 2.0;
        }
        let scale = CGDisplayModeGetPixelWidth(mode) as f64 / CGDisplayModeGetWidth(mode).max(1) as f64;
        CGDisplayModeRelease(mode);
        scale.max(1.0)
    }
}

struct Ask {
    title: &'static str,
    kinds: &'static [&'static str],
    done: Box<dyn FnOnce(Option<std::path::PathBuf>) + Send>,
}

extern "C" fn open_panel(context: *mut c_void) {
    let ask = unsafe { Box::from_raw(context as *mut Ask) };
    let chosen = unsafe {
        let app = app();
        let _: () = msg_send![&*app, activateIgnoringOtherApps: Bool::YES];
        let panel: Object = msg_send![class!(NSOpenPanel), openPanel];
        let _: () = msg_send![&*panel, setMessage: &*NSString::from_str(ask.title)];
        let kinds: Vec<Retained<NSString>> = ask.kinds.iter().map(|k| NSString::from_str(k)).collect();
        let pointers: Vec<*const NSString> = kinds.iter().map(Retained::as_ptr).collect();
        let pointers = pointers.as_ptr().cast::<*const AnyObject>();
        let list: Object = msg_send![class!(NSArray), arrayWithObjects: pointers, count: kinds.len()];
        let _: () = msg_send![&*panel, setAllowedFileTypes: &*list];
        let answer: isize = msg_send![&*panel, runModal];
        let url: Option<Object> = msg_send![&*panel, URL];
        let path: Option<Retained<NSString>> = match url.filter(|_| answer == 1) {
            Some(url) => msg_send![&*url, path],
            None => None,
        };
        path.map(|p| std::path::PathBuf::from(p.to_string()))
    };
    (ask.done)(chosen);
}

/// Lets the user choose a file, once the current event has been handled, and
/// tells `done` which, if any. May be called from any thread.
pub fn choose_file(
    title: &'static str, kinds: &'static [&'static str], done: Box<dyn FnOnce(Option<std::path::PathBuf>) + Send>,
) {
    let ask = Box::into_raw(Box::new(Ask { title, kinds, done }));
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, ask.cast(), open_panel) };
}

/// Runs until `quit`.
pub fn run() {
    if QUIT.get() {
        return;
    }
    let app = app();
    unsafe {
        let _: () = msg_send![&*app, run];
    }
}

pub fn quit() {
    QUIT.set(true);
    let app = app();
    unsafe {
        let _: () = msg_send![&*app, stop: std::ptr::null::<AnyObject>()];
        // Stopping takes effect after the next event, so make one.
        let event: Option<Object> = msg_send![
            class!(NSEvent), otherEventWithType: 15usize, location: CGPoint::default(), modifierFlags: 0usize,
            timestamp: 0.0f64, windowNumber: 0isize, context: std::ptr::null::<AnyObject>(), subtype: 0i16,
            data1: 0isize, data2: 0isize
        ];
        if let Some(event) = event {
            let _: () = msg_send![&*app, postEvent: &*event, atStart: Bool::YES];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_write_what_windows_would_send() {
        assert_eq!(units(36, "\r", 0), [13]);
        assert_eq!(units(51, "\u{7f}", 0), [8]);
        assert_eq!(units(51, "\u{7f}", 1 << 19), [127]);
        assert_eq!(units(9, "v", 1 << 20), [22]);
        assert_eq!(units(0, "a", 1 << 20), [] as [u16; 0]);
        assert_eq!(units(123, "\u{f702}", 0), [] as [u16; 0]);
        assert_eq!(units(0, "\u{1f642}", 0), [0xd83d, 0xde42]);
        assert_eq!((virtual_key(34, "i"), virtual_key(96, ""), virtual_key(49, " ")), (Some(73), Some(0x74), Some(0x20)));
    }
}
