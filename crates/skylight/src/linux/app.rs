//! The loop that waits for the mouse, timers and news, and puts frames on
//! screen.

use super::{with, App, Timer};
use crate::boot;
use crate::settings::{Settings, ESCAPE};
use crate::sources::shelf::News;
use crate::sources::{post, Desktop, Event as Told};
use crate::typing::{held, Board};
use crate::window::{Windows, CANVAS, X};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::{Error, Result};
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::{Compositor, ContainerVisual};
use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

/// Fonts most systems have. Inter is built in, so it has no name here.
pub(super) const FONTS: [(&str, Option<&str>); 5] = [
    ("Inter", None),
    ("Ubuntu", Some("Ubuntu")),
    ("Noto Sans", Some("Noto Sans")),
    ("Serif", Some("DejaVu Serif")),
    ("Mono", Some("DejaVu Sans Mono")),
];
pub(super) const STARTUP: &str = "Start when you sign in";
pub(super) const LIKE_SYSTEM: &str = "Like the system";
pub(super) const UNANIMATED: &str = "Animations are switched off in the system settings";
/// Frames without a change before looking less often.
const STILL: u32 = 60;

static QUIT: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Where the pointer is on the main display, while it is over the island.
    /// Elsewhere the desktop tells nobody.
    static POINTER: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    /// Held now, and pressed since that was last asked.
    static BUTTON: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    /// Something dragged over the layer surface is above the island itself.
    static ABOVE: Cell<bool> = const { Cell::new(false) };
}

/// The island needs nothing to give the keyboard back: closing its helper
/// window makes the desktop return to the window before.
pub(super) struct Before;

/// What has to live as long as the island does.
pub(super) struct Host {
    c: Compositor,
    root: RefCell<Option<ContainerVisual>>,
    /// Pixels between the top of the window and the canvas.
    top: Cell<f32>,
    /// Tiny window that takes the keyboard while the user writes.
    typing: Window,
    /// Out of the way when last looked at.
    gone: Cell<bool>,
    timers: RefCell<HashMap<usize, (Duration, Instant)>>,
    /// Read end of the line other threads wake the loop with.
    news: UnixStream,
    wake: Arc<UnixStream>,
}

impl Host {
    pub(super) fn show(&self, root: &ContainerVisual) -> Result<()> {
        *self.root.borrow_mut() = Some(root.clone());
        Ok(())
    }

    /// A floating island hangs a little lower than the top of the window.
    fn settle(&self, top: f32) {
        if self.top.replace(top) != top {
            if let Some(root) = self.root.borrow().as_ref() {
                let _ = root.SetOffset(Vector3 { x: 0.0, y: top, z: 0.0 });
            }
        }
    }

    /// Writes a byte when events are waiting.
    pub(super) fn waker(&self, _: &Windows) -> Box<dyn Fn() + Send + Sync> {
        let wake = self.wake.clone();
        Box::new(move || {
            // A full line means the loop has been told already.
            let _ = (&*wake).write(&[1]);
        })
    }
}

pub(super) fn open() -> Result<(Windows, Compositor, Host)> {
    let windows = Windows::create()?;
    let compositor = Compositor::new()?;
    let (news, wake) = UnixStream::pair()?;
    news.set_nonblocking(true)?;
    wake.set_nonblocking(true)?;
    let (x, y, w, _) = windows.screen();
    // Lies behind the open island.
    let at = (x + w / 2, y + (40.0 * windows.scale) as i32, 1, 1);
    let events = EventMask::KEY_PRESS | EventMask::FOCUS_CHANGE | EventMask::STRUCTURE_NOTIFY;
    let host = Host {
        c: compositor.clone(),
        root: RefCell::new(None),
        top: Cell::new(0.0),
        typing: windows.x.managed("Skylight keyboard", at, true, events)?,
        gone: Cell::new(false),
        timers: RefCell::default(),
        news,
        wake: Arc::new(wake),
    };
    Ok((windows, compositor, host))
}

pub(super) fn quit() {
    QUIT.store(true, Relaxed);
}

pub(super) fn settings_proc() {}

pub(super) fn pointer() -> Option<(i32, i32)> {
    POINTER.get()
}

/// Another app may have been told that the button was let go.
pub(super) fn let_go() {
    BUTTON.set((false, false));
}

/// The button is down, or was since the last call. Only over the island.
pub(super) fn clicked() -> bool {
    let (down, was) = BUTTON.get();
    BUTTON.set((down, false));
    down || was
}

pub(super) fn watch_leave(_: &Windows) -> Result<()> {
    // X always says when the pointer leaves.
    Ok(())
}

fn asked(schema: &str, key: &str) -> Option<String> {
    let out = std::process::Command::new("gsettings").args(["get", schema, key]).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// True when two fingers up scrolls down, as most desktops start out.
pub(super) fn touchpad_flipped() -> bool {
    const FRESH: Duration = Duration::from_secs(30);
    thread_local!(static KNOWN: Cell<Option<(Instant, bool)>> = const { Cell::new(None) });
    if let Some((_, flipped)) = KNOWN.get().filter(|k| k.0.elapsed() < FRESH) {
        return flipped;
    }
    let flipped = if crate::hyprland::session() {
        crate::hyprland::natural_scroll()
    } else if crate::kde::session() {
        crate::kde::natural_scroll()
    } else {
        asked("org.gnome.desktop.peripherals.touchpad", "natural-scroll").as_deref() != Some("false")
    };
    KNOWN.set(Some((Instant::now(), flipped)));
    flipped
}

pub(super) fn animations_on() -> bool {
    if crate::hyprland::session() {
        return crate::hyprland::animations_on();
    }
    if crate::kde::session() {
        return crate::kde::animations_on();
    }
    asked("org.gnome.desktop.interface", "enable-animations").as_deref() != Some("false")
}

impl App {
    pub(super) fn start(&self, timer: Timer, after: Duration) {
        self.host.timers.borrow_mut().insert(timer as usize, (after, Instant::now() + after));
    }

    pub(super) fn stop(&self, timer: Timer) {
        self.host.timers.borrow_mut().remove(&(timer as usize));
    }

    /// Takes the keyboard while the user writes, and gives it back after.
    pub(super) fn follow_keys(&mut self) {
        let typing = self.typing();
        let conn = &self.windows.x.conn;
        if typing && self.keys.is_none() {
            self.keys = Some(Before);
            let _ = conn.map_window(self.host.typing);
            let _ = conn.flush();
            crate::launch::show(self.host.typing);
        } else if !typing && self.keys.take().is_some() {
            self.release();
        }
    }

    fn release(&self) {
        let _ = self.windows.x.conn.unmap_window(self.host.typing);
        let _ = self.windows.x.conn.flush();
    }

    /// What Windows would send to the island's window.
    pub(super) fn desktop(&mut self, news: Desktop) -> Result<()> {
        match news {
            Desktop::Key(id) => self.key(id),
            Desktop::Again => self.open_settings(crate::views::menu::Page::Look),
            Desktop::Power => self.powered(),
            Desktop::Windows => match self.front_fills() {
                Some(full) => self.filled(full),
                None => Ok(()),
            },
        }
    }

    /// Whether the window in front, where the island is, fills the screen.
    fn front_fills(&self) -> Option<bool> {
        crate::desk::full(&self.windows.whole(self.windows.on_screen(0.0, CANVAS.0, crate::views::PILL)))
    }

    /// A window that fills the screen came to the front, or left.
    fn filled(&mut self, full: bool) -> Result<()> {
        if full == self.fullscreen {
            return Ok(());
        }
        self.fullscreen = full;
        self.windows.show(!self.unseen());
        self.follow_music();
        self.look()?;
        self.refresh()
    }

    /// Pointer inside the input area in DIPs, if it is over it.
    pub(super) fn cursor(&self) -> Option<(f32, f32)> {
        let (x, y) = self.inside(POINTER.get()?)?;
        Some((x as f32 / self.ui.scale, y as f32 / self.ui.scale))
    }

    /// A place on the main display, from the corner of the part of the island
    /// that takes the mouse.
    fn inside(&self, (x, y): (i32, i32)) -> Option<(i32, i32)> {
        let left = (self.windows.screen().2 - self.windows.px(CANVAS.0)) / 2;
        let area = self.windows.area();
        let (x, y) = (x - left - area.0, y - area.1);
        (x >= 0 && x < area.2 && y >= 0 && y < area.3).then_some((x, y))
    }

    /// Window pixels to the coordinates the app works in.
    fn at(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x / self.ui.scale - self.start_x, y / self.ui.scale - self.windows.top())
    }

    /// Draws the windows in which something changed.
    fn draw(&mut self, screens: &mut Screens) -> Result<()> {
        let c = &self.host.c;
        self.host.settle(self.windows.px(self.windows.top()) as f32);
        screens.moving = c.advance();
        let island = &mut screens.island;
        let size = self.windows.size();
        match self.host.root.borrow().as_ref() {
            Some(root) if self.windows.shown() => {
                if island.stale(size, c.version(root)) {
                    island.draw(c, root, size, |p, from, to| self.windows.present(p, size.0, from, to))?;
                }
            }
            _ => island.same = island.same.saturating_add(1),
        }
        match &self.settings {
            Some(s) => {
                let f = &s.frame;
                if screens.settings.stale(f.size, c.version(&f.root)) {
                    screens.settings.draw(c, &f.root, f.size, |p, from, to| f.present(p, f.size.0, from, to))?;
                }
            }
            // It is large, and rarely open.
            None if screens.settings.size != (0, 0) => {
                screens.settings = Screen::new()?;
                crate::thrift::rest();
            }
            None => {}
        }
        screens.drawn = c.clock();
        Ok(())
    }

    /// How often to draw what moves now, in frames of the display.
    fn pace(&self, screens: &Screens, frame: Duration) -> u32 {
        // About thirty a second is plenty for a slow turn, and for snow.
        let calm = (Duration::from_millis(33).as_secs_f32() / frame.as_secs_f32()).round().max(1.0) as u32;
        match (screens.island.same.min(screens.settings.same) > STILL, self.host.c.lively()) {
            // Moving where nobody sees it, until something else happens.
            (true, _) if screens.drawn == self.host.c.clock() => 6,
            (_, false) => calm,
            _ => 1,
        }
    }
}

struct Screens {
    island: Screen,
    settings: Screen,
    moving: bool,
    /// The last change there was when they were drawn.
    drawn: u64,
}

/// The last frame of a window.
struct Screen {
    picture: Pixmap,
    sent: Vec<u8>,
    size: (u16, u16),
    /// Send everything, whatever was sent before.
    again: bool,
    /// Frames in a row in which nothing changed.
    same: u32,
    /// The last change that is on it.
    version: u64,
    /// Rows from the top that had something on them.
    lit: usize,
}

impl Screen {
    fn new() -> Result<Self> {
        let picture = Pixmap::new(1, 1).ok_or_else(|| Error::new("no memory"))?;
        Ok(Self { picture, sent: vec![], size: (0, 0), again: true, same: STILL + 1, version: 0, lit: 0 })
    }

    /// True if it must be drawn to show `version`.
    fn stale(&mut self, size: (u16, u16), version: u64) -> bool {
        let new = std::mem::replace(&mut self.version, version) != version;
        self.same = if new { 0 } else { self.same.saturating_add(1) };
        new || self.again || self.size != size
    }

    fn draw(
        &mut self, c: &Compositor, root: &ContainerVisual, size: (u16, u16), send: impl FnOnce(&[u8], u16, u16) -> Result<()>,
    ) -> Result<()> {
        let (width, height) = size;
        if self.size != size {
            self.sent = vec![0; width as usize * height as usize * 4];
            self.size = size;
            self.again = true;
        }
        let row = width as usize * 4;
        // A closed island takes few of the rows, and all below stay empty. When
        // it reaches the last one it may go on, so then all are drawn.
        const AIR: usize = 24;
        let full = height as usize;
        let mut rows = if self.again { full } else { (self.lit + AIR).next_multiple_of(64).min(full) };
        loop {
            if (self.picture.width(), self.picture.height()) != (width.into(), rows as u32) {
                let new = Pixmap::new(width.into(), rows as u32);
                self.picture = new.ok_or_else(|| Error::new("window too large"))?;
            } else {
                self.picture.fill(tiny_skia::Color::TRANSPARENT);
            }
            c.render(root, &mut self.picture);
            let last = self.picture.data().chunks_exact(row).rposition(|r| r.iter().any(|v| *v != 0));
            self.lit = last.map_or(0, |l| l + 1);
            if rows == full || self.lit < rows {
                break;
            }
            rows = full;
        }
        // X wants blue first.
        for p in self.picture.data_mut().chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let new = self.picture.data();
        let differs = |y: &usize| new[y * row..][..row] != self.sent[y * row..][..row];
        let span = if self.again {
            Some((0, rows - 1))
        } else {
            let first = (0..rows).find(differs);
            first.map(|a| (a, (0..rows).rfind(differs).unwrap_or(a)))
        };
        self.again = false;
        if let Some((from, to)) = span {
            send(new, from as u16, to as u16 + 1)?;
            self.sent[from * row..(to + 1) * row].copy_from_slice(&new[from * row..(to + 1) * row]);
        }
        Ok(())
    }
}

/// Scroll axes of a device and where each stood.
#[derive(Default)]
struct Axis {
    sideways: bool,
    number: u16,
    notch: f64,
    last: Option<f64>,
}

fn axes(x: &X, device: u16) -> Vec<Axis> {
    let asked = x.conn.xinput_xi_query_device(device).ok().and_then(|c| c.reply().ok());
    let classes = asked.into_iter().flat_map(|r| r.infos).flat_map(|i| i.classes);
    classes
        .filter_map(|c| match c.data {
            xinput::DeviceClassData::Scroll(s) => Some(Axis {
                sideways: s.scroll_type == xinput::ScrollType::HORIZONTAL,
                number: s.number,
                notch: fixed(s.increment),
                last: None,
            }),
            _ => None,
        })
        .collect()
}

fn fixed(v: xinput::Fp3232) -> f64 {
    v.integral as f64 + v.frac as f64 / 4_294_967_296.0
}

/// How far each scroll axis moved, in wheel units of 120 a notch.
fn scrolled(known: &mut Vec<Axis>, mask: &[u32], values: &[xinput::Fp3232]) -> Vec<(bool, f32)> {
    let mut moved = vec![];
    let set = (0..mask.len() * 32).filter(|i| mask[i / 32] >> (i % 32) & 1 == 1);
    for (number, value) in set.zip(values) {
        let Some(axis) = known.iter_mut().find(|a| usize::from(a.number) == number) else { continue };
        let value = fixed(*value);
        if let Some(last) = axis.last.replace(value) {
            if axis.notch != 0.0 && value != last {
                let notches = ((value - last) / axis.notch) as f32;
                // Windows counts up and to the right as positive.
                moved.push((axis.sideways, 120.0 * if axis.sideways { notches } else { -notches }));
            }
        }
    }
    moved
}

struct Loop {
    x: Arc<X>,
    devices: HashMap<u16, Vec<Axis>>,
    board: Board,
    typing: Window,
    /// The helper window has the keyboard.
    focused: bool,
    /// Last move over the settings window, passed on once nothing newer waits.
    over: Option<(i16, i16)>,
}

/// For what the mouse does. Out of the way, the edge only waits for a call.
fn live(f: impl FnOnce(&mut App) -> Result<()>) -> Option<Result<()>> {
    with(|a| if a.gone() { Ok(()) } else { f(a) })
}

/// Whole pixels and parts of them, as the input extension sends them.
fn parts(x: i32, y: i32) -> (f32, f32) {
    (x as f32 / 65536.0, y as f32 / 65536.0)
}

/// Remembers where the pointer is now.
fn seen(x: i32, y: i32) {
    let corner = with(|a| a.windows.screen()).unwrap_or_default();
    POINTER.set(Some(((x >> 16) - corner.0, (y >> 16) - corner.1)));
}

impl Loop {
    fn event(&mut self, event: Event, screens: &mut Screens) -> Option<Result<()>> {
        let settings = with(|a| a.settings.as_ref().map(|s| s.frame.window)).flatten();
        if !matches!(event, Event::MotionNotify(_)) {
            report(self.catch_up());
        }
        match event {
            Event::XinputMotion(e) => {
                seen(e.root_x, e.root_y);
                let device = self.devices.entry(e.sourceid).or_insert_with(|| axes(&self.x, e.sourceid));
                let moved = scrolled(device, &e.valuator_mask, &e.axisvalues);
                if moved.is_empty() {
                    return live(|a| { let (x, y) = a.at(parts(e.event_x, e.event_y)); a.moved(x, y) });
                }
                // With Shift, a wheel moves sideways, as everywhere else.
                let shift = e.mods.effective & 1 != 0;
                for (sideways, delta) in moved {
                    let turned = shift && !sideways;
                    let done = live(|a| a.wheel(if turned { -delta } else { delta }, sideways || turned));
                    if let Some(Err(e)) = done {
                        return Some(Err(e));
                    }
                }
                None
            }
            // Devices without scroll axes report notches as buttons 4 to 7.
            // Where there are axes, these only repeat them.
            Event::XinputButtonPress(e) if (4..=7).contains(&e.detail) => {
                if e.flags.contains(xinput::PointerEventFlags::POINTER_EMULATED) {
                    return None;
                }
                let delta = if matches!(e.detail, 4 | 7) { 120.0 } else { -120.0 };
                let turned = e.mods.effective & 1 != 0 && e.detail < 6;
                live(|a| a.wheel(if turned { -delta } else { delta }, e.detail > 5 || turned))
            }
            Event::XinputButtonPress(e) if e.detail == 1 => {
                seen(e.root_x, e.root_y);
                BUTTON.set((true, true));
                live(|a| { let (x, y) = a.at(parts(e.event_x, e.event_y)); a.down(x, y) })
            }
            Event::XinputButtonRelease(e) if e.detail == 1 => {
                BUTTON.set((false, BUTTON.get().1));
                live(|a| { let (x, y) = a.at(parts(e.event_x, e.event_y)); a.up(x, y) })
            }
            Event::XinputButtonRelease(e) if e.detail == 3 => live(App::settings),
            // Not a move yet: when the island comes back, XWayland has the pointer
            // enter where it last saw it. A real one moves right after.
            Event::XinputEnter(_) => {
                // Scrolling elsewhere moved the axes meanwhile.
                self.devices.values_mut().flatten().for_each(|a| a.last = None);
                None
            }
            Event::XinputLeave(e) if e.mode == xinput::NotifyMode::NORMAL => {
                POINTER.set(None);
                live(App::left_island)
            }
            Event::Expose(e) => {
                let screen = if e.window == self.x.window { &mut screens.island } else { &mut screens.settings };
                screen.again = true;
                None
            }
            Event::RandrScreenChangeNotify(_) => {
                screens.island.again = true;
                with(App::display_changed)
            }
            Event::PropertyNotify(e) if e.window == self.x.root => {
                if e.atom == self.x.atoms._NET_WORKAREA || e.atom == Atom::from(AtomEnum::RESOURCE_MANAGER) {
                    with(App::display_changed)
                } else if e.atom == self.x.atoms._NET_ACTIVE_WINDOW {
                    self.watch_fullscreen()
                } else {
                    None
                }
            }
            Event::MappingNotify(_) => {
                self.board = Board::read(&self.x);
                None
            }
            // Without a window manager nobody else would give it the keyboard.
            Event::MapNotify(e) if e.window == self.typing => {
                let _ = self.x.conn.set_input_focus(InputFocus::PARENT, self.typing, x11rb::CURRENT_TIME);
                let _ = self.x.conn.flush();
                None
            }
            Event::FocusIn(e) if e.event == self.typing => {
                self.focused = true;
                None
            }
            // Grabbing the keyboard for a moment is not leaving.
            Event::FocusOut(e) if e.event == self.typing && matches!(e.mode, NotifyMode::NORMAL | NotifyMode::WHILE_GRABBED) => {
                std::mem::take(&mut self.focused).then(|| with(|a| {
                    a.release();
                    a.unfocused()
                }))?
            }
            Event::KeyPress(e) if e.event == self.typing => {
                for unit in self.board.text(e.detail, e.state.into()) {
                    if let Some(Err(e)) = with(|a| a.typed(unit)) {
                        return Some(Err(e));
                    }
                }
                None
            }
            // Something is dragged above the island.
            Event::ClientMessage(e) if e.window == self.x.window => {
                crate::catch::pass(&self.x.conn, &e, |at| {
                    let corner = with(|a| a.windows.screen()).unwrap_or_default();
                    // The pointer itself is not told of meanwhile.
                    let at = at.map(|(x, y)| (i32::from(x) - corner.0, i32::from(y) - corner.1));
                    POINTER.set(at);
                    with(|a| !a.gone() && at.is_some_and(|at| a.inside(at).is_some())).unwrap_or(false)
                });
                None
            }
            event => self.adjust(event, settings?),
        }
    }

    /// Passes the last move on to the settings window.
    fn catch_up(&mut self) -> Option<Result<()>> {
        let (x, y) = self.over.take()?;
        with(|a| {
            let s = a.ui.scale;
            a.adjust(|settings, ui| settings.moved(ui, f32::from(x) / s, f32::from(y) / s))
        })
    }

    /// What happens to the settings window.
    fn adjust(&mut self, event: Event, window: Window) -> Option<Result<()>> {
        match event {
            Event::MotionNotify(e) if e.event == window => {
                self.over = Some((e.event_x, e.event_y));
                None
            }
            Event::ButtonPress(e) if e.event == window && e.detail == 1 => with(|a| {
                let s = a.ui.scale;
                // Free places at the top move the window.
                if a.settings.as_ref().is_some_and(|w| w.grips(f32::from(e.event_x) / s, f32::from(e.event_y) / s)) {
                    a.windows.x.drag(window, (e.root_x, e.root_y));
                    return Ok(());
                }
                a.adjust(|settings, ui| settings.down(ui, f32::from(e.event_x) / s, f32::from(e.event_y) / s))
            }),
            Event::ButtonPress(e) if e.event == window && matches!(e.detail, 4 | 5) => {
                let delta = if e.detail == 4 { 120.0 } else { -120.0 };
                with(|a| a.adjust(|s, ui| s.wheel(ui, delta).map(|_| None)))
            }
            Event::ButtonRelease(e) if e.event == window && e.detail == 1 => with(|a| {
                let x = f32::from(e.event_x) / a.ui.scale;
                a.adjust(|s, ui| s.up(ui, x))
            }),
            Event::LeaveNotify(e) if e.event == window && e.mode == NotifyMode::NORMAL => {
                with(|a| a.adjust(|s, ui| s.left(ui).map(|_| None)))
            }
            Event::KeyPress(e) if e.event == window => {
                if let Some(number) = self.board.number(e.detail) {
                    let done = with(|a| a.adjust(|s, _| {
                        s.frame.mods.set(held(e.state.into()));
                        Ok(if s.hears(number) { s.key(number) } else { None })
                    }));
                    if matches!(done, Some(Err(_))) {
                        return done;
                    }
                }
                for unit in self.board.text(e.detail, e.state.into()) {
                    let done = with(|a| a.adjust(|s, _| Ok(s.typed(unit))));
                    if matches!(done, Some(Err(_))) {
                        return done;
                    }
                }
                None
            }
            Event::FocusIn(e) if e.event == window && e.mode == NotifyMode::NORMAL => with(App::returned),
            // Another window takes the keys now, so stop waiting for them.
            Event::FocusOut(e) if e.event == window && e.mode == NotifyMode::NORMAL => {
                with(|a| a.adjust(|s: &mut Settings, _| Ok(if s.listens() { s.key(ESCAPE) } else { None })))
            }
            Event::ClientMessage(e) if e.window == window && e.data.as_data32()[0] == self.x.atoms.WM_DELETE_WINDOW => {
                with(App::close_settings)
            }
            _ => None,
        }
    }

    /// Notes whether the window in front fills the screen, where the desktop
    /// does not tell. Only windows of X programs can be seen from here.
    fn watch_fullscreen(&mut self) -> Option<Result<()>> {
        if crate::desk::sees() {
            return None;
        }
        let full = crate::launch::front().is_some_and(|w| {
            let states = self.x.conn.get_property(false, w, self.x.atoms._NET_WM_STATE, AtomEnum::ATOM, 0, 32);
            let states = states.ok().and_then(|c| c.reply().ok());
            states.is_some_and(|r| r.value32().is_some_and(|mut v| v.any(|a| a == self.x.atoms._NET_WM_STATE_FULLSCREEN)))
        });
        with(|a| a.filled(full))
    }
}

/// Keeps the edge of the screen in step with the island. Called back, it may
/// appear right under a pointer that does not move.
fn follow_edge() -> Option<Result<()>> {
    with(|a| {
        let gone = a.gone();
        a.windows.call(gone && a.config.edge);
        let back = a.host.gone.replace(gone) && !gone;
        match POINTER.get().filter(|p| back && a.inside(*p).is_some()) {
            Some((x, y)) => {
                let left = (a.windows.screen().2 - a.windows.px(CANVAS.0)) / 2;
                let (x, y) = a.at(((x - left) as f32, y as f32));
                a.moved(x, y)
            }
            None => Ok(()),
        }
    })
}

fn report(done: Option<Result<()>>) {
    if let Some(Err(_e)) = done {
        #[cfg(debug_assertions)]
        eprintln!("{_e:?}");
    }
}

/// Sleeps until X, Wayland or another thread has something, or for `time`.
fn sleep(x: i32, news: i32, wl: Option<i32>, time: Option<Duration>) {
    let mut all = [
        libc::pollfd { fd: x, events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: news, events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: wl.unwrap_or(-1), events: libc::POLLIN, revents: 0 },
    ];
    let count = if wl.is_some() { 3 } else { 2 };
    let time = time.map(|t| libc::timespec {
        tv_sec: t.as_secs() as libc::time_t,
        tv_nsec: t.subsec_nanos().into(),
    });
    let time = time.as_ref().map_or(std::ptr::null(), |t| t as *const _);
    unsafe { libc::ppoll(all.as_mut_ptr(), count, time, std::ptr::null()) };
}

/// Something is dragged to `at` on the layer surface.
fn hovered(at: (f32, f32)) {
    let origin = with(|a| a.windows.origin()).unwrap_or(0);
    let at = (origin + at.0 as i32, at.1 as i32);
    POINTER.set(Some(at));
    let above = with(|a| !a.gone() && a.inside(at).is_some()).unwrap_or(false);
    if ABOVE.replace(above) != above {
        post(Told::Shelf(News::Above(above)));
    }
}

fn handle_wayland(events: Vec<crate::wayland::PointerEvent>, pos: &mut (f32, f32)) {
    use crate::wayland::{button_kind, PointerEvent};
    for ev in events {
        match ev {
            PointerEvent::Enter(x, y) => {
                *pos = (x, y);
                let origin = with(|a| a.windows.origin()).unwrap_or(0);
                POINTER.set(Some((origin + x as i32, y as i32)));
                report(live(|a| { let (lx, ly) = a.at((x, y)); a.moved(lx, ly) }));
            }
            PointerEvent::Motion(x, y) => {
                *pos = (x, y);
                let origin = with(|a| a.windows.origin()).unwrap_or(0);
                POINTER.set(Some((origin + x as i32, y as i32)));
                report(live(|a| { let (lx, ly) = a.at((x, y)); a.moved(lx, ly) }));
            }
            PointerEvent::Button { button, pressed } => match button_kind(button) {
                Some(false) if pressed => {
                    BUTTON.set((true, true));
                    let p = *pos;
                    report(live(|a| { let (lx, ly) = a.at(p); a.down(lx, ly) }));
                }
                Some(false) => {
                    BUTTON.set((false, BUTTON.get().1));
                    let p = *pos;
                    report(live(|a| { let (lx, ly) = a.at(p); a.up(lx, ly) }));
                }
                Some(true) if !pressed => {
                    report(live(App::settings));
                }
                _ => {}
            },
            PointerEvent::Scroll { sideways, delta } => {
                report(live(|a| a.wheel(delta, sideways)));
            }
            PointerEvent::Leave => {
                POINTER.set(None);
                report(live(App::left_island));
            }
            PointerEvent::Dragged(x, y) => {
                post(Told::Shelf(News::Near));
                hovered((x, y));
            }
            PointerEvent::Hovered(x, y) => hovered((x, y)),
            PointerEvent::Left => {
                if ABOVE.replace(false) {
                    post(Told::Shelf(News::Above(false)));
                }
                post(Told::Shelf(News::Over));
            }
            PointerEvent::Dropped => {
                let above = ABOVE.replace(false);
                if with(|a| a.windows.drop_here(above && a.config.shelf)) != Some(true) {
                    post(Told::Shelf(News::Above(false)));
                    post(Told::Shelf(News::Over));
                }
            }
            PointerEvent::Carried => post(Told::Dropped),
        }
    }
}

pub(super) fn listen() -> Result<()> {
    crate::desk::start();
    let Some((x, typing)) = with(|a| (a.windows.x.clone(), a.host.typing)) else { return Ok(()) };
    let mut screens = Screens { island: Screen::new()?, settings: Screen::new()?, moving: false, drawn: 0 };
    let mut frame = with(|a| a.windows.frame()).unwrap_or(Duration::from_millis(16));
    // When the next picture of a running animation is due.
    let mut due_at = Instant::now();
    // When the last one was drawn.
    let mut last = due_at;
    let mut state = Loop {
        x: x.clone(), devices: HashMap::new(), board: Board::read(&x), typing, focused: false, over: None,
    };
    let mut wl_pos = (0.0f32, 0.0f32);
    while !QUIT.load(Relaxed) && !boot::asked_to_quit() {
        if screens.island.again {
            frame = with(|a| a.windows.frame()).unwrap_or(frame);
        }
        loop {
            match x.conn.poll_for_event() {
                Ok(Some(event)) => report(state.event(event, &mut screens)),
                Ok(None) => break,
                // The session ended.
                Err(_) => return Ok(()),
            }
        }
        if let Some(wl_events) = with(|a| a.windows.poll_wayland()) {
            if !wl_events.is_empty() {
                handle_wayland(wl_events, &mut wl_pos);
            }
        }
        report(state.catch_up());
        // A drag out of the layer surface has to begin while the button is held.
        with(|a| a.windows.carry());
        // News from the sources.
        let woken = with(|a| {
            let mut bytes = [0u8; 64];
            let mut any = false;
            while (&a.host.news).read(&mut bytes).is_ok_and(|n| n > 0) {
                any = true;
            }
            any
        });
        if woken == Some(true) {
            report(with(App::drain));
        }
        // Timers that are due go again after the same time until stopped.
        let now = Instant::now();
        let due = with(|a| {
            let mut timers = a.host.timers.borrow_mut();
            let due: Vec<usize> = timers.iter().filter(|(_, t)| t.1 <= now).map(|(id, _)| *id).collect();
            for id in &due {
                if let Some(t) = timers.get_mut(id) {
                    t.1 = now + t.0;
                }
            }
            due
        });
        for id in due.into_iter().flatten() {
            report(with(|a| a.timer(id)));
        }
        report(follow_edge());
        // An animation is drawn once for each picture of the display, however
        // often the mouse reports. Anything else is drawn right away.
        // Something quicker may have begun since the beat was set.
        let hurry = due_at > last + frame && with(|a| a.pace(&screens, frame)) == Some(1);
        if hurry {
            due_at = last + frame;
        }
        if !screens.moving || Instant::now() >= due_at {
            report(with(|a| a.draw(&mut screens)));
            last = Instant::now();
            let pace = frame * with(|a| a.pace(&screens, frame)).unwrap_or(1);
            // Keeps an even beat, without rushing to catch up after a gap.
            due_at = (due_at + pace).max(last + pace / 2);
        }
        // Replies to requests may have pulled events in already.
        if let Ok(Some(event)) = x.conn.poll_for_event() {
            report(state.event(event, &mut screens));
            continue;
        }
        let wait = with(|a| {
            let next = a.host.timers.borrow().values().map(|t| t.1).min();
            let next = next.map(|t| t.saturating_duration_since(Instant::now()));
            let beat = screens.moving.then(|| due_at.saturating_duration_since(Instant::now()));
            let news = a.host.news.as_raw_fd();
            let wl = a.windows.wayland_fd();
            // What was read while a surface was set up is not on the line any more.
            let next = if a.windows.wayland_waiting() { Some(Duration::ZERO) } else { next.into_iter().chain(beat).min() };
            (next, news, wl)
        });
        if let Some((time, news, wl)) = wait {
            sleep(x.conn.stream().as_raw_fd(), news, wl, time);
        }
    }
    crate::desk::stop();
    crate::drag::tidy();
    if let Some(count) = with(|a| a.config.keys.len()) {
        crate::keys::stop(count);
    }
    Ok(())
}
