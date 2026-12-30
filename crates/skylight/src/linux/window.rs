//! One transparent window through XWayland that the desktop does not manage.
//! It covers the canvas, and only the island itself takes the mouse.

use crate::sources::clips;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::{Error, Result};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// Canvas in DIPs. Large enough for the biggest view plus spring overshoot.
pub const CANVAS: (f32, f32) = (820.0, 400.0);
/// Air above the island when it floats. A notch has none.
const TOP: f32 = 8.0;

/// Height in DIPs from the top of the window to the bottom of the screen.
static SPACE: AtomicU32 = AtomicU32::new(640);

/// Tallest an island may get: down to the bottom of the screen, with some air.
pub fn tallest(_: f32) -> f32 {
    (SPACE.load(Relaxed) as f32 - TOP - 24.0).max(CANVAS.1 - 40.0)
}

x11rb::atom_manager! {
    pub Atoms: Cookie {
        _NET_WORKAREA,
        _NET_ACTIVE_WINDOW,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_PID,
        _NET_WM_NAME,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_MOVERESIZE,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_DESKTOP,
        _NET_CURRENT_DESKTOP,
        _NET_CLIENT_LIST,
        _NET_FRAME_EXTENTS,
        _GTK_FRAME_EXTENTS,
        _GTK_THEME_VARIANT,
        _MOTIF_WM_HINTS,
        _NET_WM_WINDOW_TYPE_UTILITY,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        CLIPBOARD,
        TARGETS,
        SKYLIGHT,
        UTF8_STRING,
    }
}

pub fn failed(e: impl std::fmt::Display) -> Error {
    Error::new(format!("X11: {e}"))
}

/// Part of the top edge that calls the island, in DIPs.
const CALL: f32 = 200.0;

/// As in Windows, from which the shared code knows it. In pixels, from the
/// top left of the main display.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub fn meets(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// The connection and what never changes about the window.
pub struct X {
    pub conn: RustConnection,
    pub root: Window,
    pub window: Window,
    pub atoms: Atoms,
    gc: Gcontext,
    /// What a window needs that can be seen through.
    clear: (Visualid, Colormap),
}

thread_local!(static MINE: RefCell<Option<Arc<X>>> = const { RefCell::new(None) });

/// The connection of the island, for its other windows.
pub fn connection() -> Result<Arc<X>> {
    MINE.with_borrow(Clone::clone).ok_or_else(|| Error::new("no window yet"))
}

pub struct Windows {
    pub x: Arc<X>,
    /// Window id, for the parts that need only that.
    pub input: u32,
    pub scale: f32,
    /// Height of the canvas now, in DIPs. Grows only for a tall view.
    pub room: f32,
    /// Hangs from the edge of the screen.
    notch: bool,
    shown: Cell<bool>,
    /// Takes the mouse. If not, only the edge that calls the island does.
    listening: Cell<bool>,
    /// Whether that edge is wanted at all.
    call: Cell<bool>,
    /// Part that takes the mouse while it does, in pixels of the window.
    area: Cell<(i32, i32, i32, i32)>,
    /// What X was told last.
    told: Cell<Option<(i32, i32, i32, i32)>>,
    /// Main display: x, y, width and height.
    screen: Cell<(i32, i32, i32, i32)>,
    /// Native Wayland layer-shell surface, when the compositor supports it.
    layer: RefCell<Option<crate::wayland::LayerWindow>>,
}

/// The scale the desktop asks X programs to draw at.
fn scale_of(conn: &RustConnection, root: Window) -> f32 {
    let read = conn.get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16);
    let text = read.ok().and_then(|c| c.reply().ok()).map(|r| String::from_utf8_lossy(&r.value).into_owned());
    let dpi = text.and_then(|t| {
        t.lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f32>().ok())
    });
    dpi.map_or(1.0, |d| (d / 96.0).clamp(0.5, 4.0))
}

impl Windows {
    pub fn create() -> Result<Self> {
        let (conn, number) = x11rb::connect(None).map_err(failed)?;
        let screen = conn.setup().roots[number].clone();
        let root = screen.root;
        let visual = screen
            .allowed_depths
            .iter()
            .filter(|d| d.depth == 32)
            .flat_map(|d| &d.visuals)
            .find(|v| v.class == VisualClass::TRUE_COLOR)
            .map(|v| v.visual_id)
            .ok_or_else(|| Error::new("this display cannot show transparent windows"))?;
        let colors = conn.generate_id().map_err(failed)?;
        conn.create_colormap(ColormapAlloc::NONE, colors, root, visual).map_err(failed)?;
        let window = conn.generate_id().map_err(failed)?;
        let aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(colors)
            .override_redirect(1)
            .event_mask(EventMask::EXPOSURE);
        conn.create_window(32, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &aux)
            .map_err(failed)?;
        let gc = conn.generate_id().map_err(failed)?;
        conn.create_gc(gc, window, &CreateGCAux::new()).map_err(failed)?;
        let atoms = Atoms::new(&conn).map_err(failed)?.reply().map_err(failed)?;
        conn.change_property8(PropMode::REPLACE, window, AtomEnum::WM_NAME, AtomEnum::STRING, b"Skylight")
            .map_err(failed)?;
        conn.change_property8(PropMode::REPLACE, window, AtomEnum::WM_CLASS, AtomEnum::STRING, b"skylight\0Skylight\0")
            .map_err(failed)?;
        conn.change_property32(PropMode::REPLACE, window, atoms._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()])
            .map_err(failed)?;

        // Changes to the screen, the panels and the window in front.
        let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        conn.change_window_attributes(root, &watch).map_err(failed)?;
        conn.randr_query_version(1, 5).map_err(failed)?.reply().map_err(failed)?;
        conn.randr_select_input(root, x11rb::protocol::randr::NotifyMask::SCREEN_CHANGE).map_err(failed)?;
        // Smooth scrolling needs the input extension.
        conn.xinput_xi_query_version(2, 2).map_err(failed)?.reply().map_err(failed)?;
        let mask = XIEventMask::MOTION | XIEventMask::BUTTON_PRESS | XIEventMask::BUTTON_RELEASE
            | XIEventMask::ENTER | XIEventMask::LEAVE;
        let all = xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![mask] };
        conn.xinput_xi_select_events(window, &[all]).map_err(failed)?;

        let scale = scale_of(&conn, root);
        let init_w = (CANVAS.0 * scale).round() as u32;
        let init_h = ((CANVAS.1 + TOP) * scale).round() as u32;
        // KDE Plasma has layer shell too, but keeps the X window that it was made for.
        let layer = (!crate::kde::session())
            .then(|| crate::wayland::LayerWindow::open(init_w, init_h, screen.width_in_pixels.into()))
            .flatten();
        let x = Arc::new(X { conn, root, window, atoms, gc, clear: (visual, colors) });
        MINE.set(Some(x.clone()));
        let me = Self {
            x, input: window, scale, room: CANVAS.1, notch: false,
            shown: Cell::new(false),
            listening: Cell::new(true),
            call: Cell::new(true),
            area: Cell::default(),
            told: Cell::new(None),
            screen: Cell::default(),
            layer: RefCell::new(layer),
        };
        me.place()?;
        if me.layer.borrow().is_none() {
            me.settle();
        }
        me.show(true);
        Ok(me)
    }

    /// Waits until the desktop looks after windows. The first X program after
    /// signing in is a little early, and what it opens then is never shown.
    fn settle(&self) {
        let start = std::time::Instant::now();
        let ready = || {
            let root = self.x.conn.get_window_attributes(self.x.root).ok()?.reply().ok()?;
            let list = self.x.conn.get_property(false, self.x.root, self.x.atoms._NET_CLIENT_LIST, AtomEnum::ANY, 0, 0);
            let listed = list.ok()?.reply().ok()?.type_ != x11rb::NONE;
            Some(listed && root.all_event_masks.contains(EventMask::SUBSTRUCTURE_REDIRECT))
        };
        // There may be nobody to do so.
        while ready() == Some(false) && start.elapsed() < std::time::Duration::from_secs(1) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Time between two pictures on the display.
    pub fn frame(&self) -> std::time::Duration {
        let asked = self.x.conn.randr_get_screen_info(self.x.root).ok().and_then(|c| c.reply().ok());
        let rate = asked.map_or(0, |r| r.rate);
        let rate = if rate == 0 { 60 } else { rate.clamp(30, 240) };
        std::time::Duration::from_secs(1) / u32::from(rate)
    }

    /// Current scale of the desktop.
    pub fn real_scale(&self) -> f32 {
        scale_of(&self.x.conn, self.x.root)
    }

    /// The main display, as (x, y, width, height).
    fn display(&self) -> Result<(i32, i32, i32, i32)> {
        let found = self.x.conn.randr_get_monitors(self.x.root, true).map_err(failed)?.reply().ok();
        let main = found.and_then(|f| f.monitors.iter().find(|m| m.primary).or_else(|| f.monitors.first()).cloned());
        if let Some(main) = main {
            return Ok((main.x.into(), main.y.into(), main.width.into(), main.height.into()));
        }
        let root = self.x.conn.get_geometry(self.x.root).map_err(failed)?.reply().map_err(failed)?;
        Ok((0, 0, root.width.into(), root.height.into()))
    }

    pub fn screen(&self) -> (i32, i32, i32, i32) {
        self.screen.get()
    }

    /// Only a Mac has a camera to wrap around.
    pub fn camera(&self) -> Option<crate::views::Camera> {
        None
    }

    pub fn top(&self) -> f32 {
        if self.notch { 0.0 } else { TOP }
    }

    /// Changes between floating and hanging from the edge.
    pub fn hang(&mut self, notch: bool) -> Result<()> {
        self.notch = notch;
        self.place()
    }

    /// Part of the canvas in pixels on the main display, `height` in DIPs.
    pub fn on_screen(&self, left: f32, width: f32, height: f32) -> RECT {
        let (x, y) = (self.origin() + self.px(left), self.px(self.top()));
        RECT { left: x, top: y, right: x + self.px(width), bottom: y + self.px(height) }
    }

    /// True while an app window covers part of `area`.
    pub fn covered(&self, area: RECT) -> bool {
        crate::launch::covered(&self.whole(area))
    }

    /// The same area, from the corner of all displays together.
    pub fn whole(&self, area: RECT) -> RECT {
        let (x, y, ..) = self.screen.get();
        RECT { left: area.left + x, top: area.top + y, right: area.right + x, bottom: area.bottom + y }
    }

    pub fn origin(&self) -> i32 {
        (self.screen.get().2 - self.px(CANVAS.0)) / 2
    }

    pub fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    /// Size of the window in pixels: the canvas and the air above it.
    pub fn size(&self) -> (u16, u16) {
        (self.px(CANVAS.0) as u16, self.px(self.room + self.top()) as u16)
    }

    /// Puts the window at the top centre of the main display.
    pub fn place(&self) -> Result<()> {
        let screen = self.display()?;
        self.screen.set(screen);
        SPACE.store((screen.3 as f32 / self.scale) as u32, Relaxed);
        let (width, height) = self.size();
        if let Some(layer) = self.layer.borrow_mut().as_mut() {
            let all = self.x.conn.get_geometry(self.x.root).map_err(failed)?.reply().map_err(failed)?.width;
            layer.resize(u32::from(width), u32::from(height), all.into());
            return Ok(());
        }
        let aux = ConfigureWindowAux::new()
            .x(screen.0 + self.origin())
            .y(screen.1)
            .width(u32::from(width))
            .height(u32::from(height))
            .stack_mode(StackMode::ABOVE);
        self.x.conn.configure_window(self.x.window, &aux).map_err(failed)?;
        self.flush()
    }

    /// Takes the mouse over `width` x `height` DIPs starting at canvas x
    /// `left`. With `edge` also over the air above it.
    pub fn fit_input(&self, left: f32, width: f32, height: f32, edge: bool) -> Result<()> {
        // A hidden island leaves a thin strip on the screen edge to find it by.
        let (top, height) = match (height > 0.0, edge) {
            (false, _) => (0, 2),
            (true, true) => (0, self.px(self.top() + height)),
            (true, false) => (self.px(self.top()), self.px(height)),
        };
        self.area.set((self.px(left), top, self.px(width.max(0.0)), height));
        self.tell()
    }

    /// Lets every click through to what is below, or takes them again.
    pub fn listen(&self, on: bool) {
        self.listening.set(on);
        let _ = self.tell();
    }

    /// Whether the edge of the screen should call the island. The pointer is
    /// only known while it is over this window, so that takes a thin strip.
    pub fn call(&self, on: bool) {
        if self.call.replace(on) != on {
            let _ = self.tell();
        }
    }

    fn tell(&self) -> Result<()> {
        let area = match (self.listening.get(), self.call.get()) {
            (true, _) => self.area.get(),
            (false, true) => (self.px((CANVAS.0 - CALL) / 2.0), 0, self.px(CALL), 1),
            (false, false) => (0, 0, 0, 0),
        };
        if self.told.replace(Some(area)) == Some(area) {
            return Ok(());
        }
        if let Some(layer) = self.layer.borrow_mut().as_mut() {
            layer.set_input_region(area.0, area.1, area.2, area.3);
            return Ok(());
        }
        let part = Rectangle { x: area.0 as i16, y: area.1 as i16, width: area.2 as u16, height: area.3 as u16 };
        let parts = if area.2 > 0 && area.3 > 0 { vec![part] } else { vec![] };
        self.x.conn
            .shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, self.x.window, 0, 0, &parts)
            .map_err(failed)?;
        self.flush()
    }

    /// The part that takes the mouse: x, y, width and height.
    pub fn area(&self) -> (i32, i32, i32, i32) {
        self.area.get()
    }

    pub fn shown(&self) -> bool {
        self.shown.get()
    }

    /// X cannot keep a window out of screenshots.
    pub fn private(&self, _: bool) {}

    pub fn show(&self, show: bool) {
        if self.shown.replace(show) != show {
            if let Some(layer) = self.layer.borrow_mut().as_mut() {
                layer.show(show);
                return;
            }
            let _ = if show { self.x.conn.map_window(self.x.window) } else { self.x.conn.unmap_window(self.x.window) };
            let _ = self.flush();
        }
    }

    /// True while the user works in a window of this app.
    pub fn in_front(&self) -> bool {
        crate::launch::in_front(&[std::process::id()])
    }

    /// Sends rows `from..to` of a picture of the whole window, as BGRA.
    pub fn present(&self, pixels: &[u8], width: u16, from: u16, to: u16) -> Result<()> {
        if let Some(layer) = self.layer.borrow_mut().as_mut() {
            layer.present(pixels, width, from, to);
            return Ok(());
        }
        self.x.present((self.x.window, self.x.gc, 32), pixels, width, from, to)
    }

    /// File descriptor of the Wayland layer-shell connection, when active.
    pub fn wayland_fd(&self) -> Option<std::os::fd::RawFd> {
        self.layer.borrow().as_ref().map(|l| l.fd())
    }

    /// True while some of those have been read and not yet taken.
    pub fn wayland_waiting(&self) -> bool {
        self.layer.borrow().as_ref().is_some_and(|l| l.waiting())
    }

    /// Drains pending Wayland pointer events from the layer-shell surface.
    pub fn poll_wayland(&self) -> Vec<crate::wayland::PointerEvent> {
        let heard = self.layer.borrow_mut().as_mut().map(|l| l.dispatch());
        match heard {
            None => vec![],
            Some(Some(events)) => events,
            Some(None) => {
                eprintln!("Skylight: lost the Wayland surface, so the island is an X window now");
                let _ = self.leave_wayland();
                vec![crate::wayland::PointerEvent::Leave]
            }
        }
    }

    /// Goes back to the X window.
    fn leave_wayland(&self) -> Result<()> {
        self.layer.borrow_mut().take();
        self.told.set(None);
        self.place()?;
        self.settle();
        if self.shown.get() {
            self.x.conn.map_window(self.x.window).map_err(failed)?;
        }
        self.tell()?;
        self.flush()
    }

    /// Takes or refuses what was dragged onto the layer surface and let go.
    pub fn drop_here(&self, wanted: bool) -> bool {
        self.layer.borrow_mut().as_mut().is_some_and(|l| l.drop_here(wanted))
    }

    /// Begins the drag out of the island that was asked for, if one was.
    pub fn carry(&self) {
        let Some(offers) = crate::wayland::pending() else { return };
        if !self.layer.borrow_mut().as_mut().is_some_and(|l| l.carry(offers)) {
            crate::sources::post(crate::sources::Event::Dropped);
        }
    }

    fn flush(&self) -> Result<()> {
        self.x.conn.flush().map_err(failed)
    }
}

impl X {
    /// Lets the desktop move a window until the button is let go.
    pub fn drag(&self, window: Window, at: (i16, i16)) {
        let what = [at.0 as u32, at.1 as u32, 8, 1, 1];
        let event = ClientMessageEvent::new(32, window, self.atoms._NET_WM_MOVERESIZE, what);
        let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        // The press belongs to this program until it says otherwise.
        let _ = self.conn.ungrab_pointer(x11rb::CURRENT_TIME);
        let _ = self.conn.send_event(false, self.root, to, event);
        let _ = self.conn.flush();
    }

    /// Names a window, for old desktops and for current ones.
    pub fn rename(&self, window: Window, title: &str) -> Result<()> {
        let names = [(AtomEnum::WM_NAME.into(), AtomEnum::STRING.into()), (self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING)];
        for (what, kind) in names {
            self.conn.change_property8(PropMode::REPLACE, window, what, kind, title.as_bytes()).map(drop).map_err(failed)?;
        }
        Ok(())
    }

    /// Makes a window that the desktop manages and gives the keyboard to, without
    /// a title bar. A `helper` is never seen.
    pub fn managed(&self, title: &str, (x, y, w, h): (i32, i32, u16, u16), helper: bool, events: EventMask) -> Result<Window> {
        let window = self.conn.generate_id().map_err(failed)?;
        let (visual, colours) = self.clear;
        let aux = CreateWindowAux::new().event_mask(events).background_pixel(0).border_pixel(0).colormap(colours);
        let kind = WindowClass::INPUT_OUTPUT;
        self.conn.create_window(32, window, self.root, x as i16, y as i16, w, h, 0, kind, visual, &aux).map_err(failed)?;
        let a = &self.atoms;
        let text = |what: Atom, kind: Atom, value: &[u8]| {
            self.conn.change_property8(PropMode::REPLACE, window, what, kind, value).map(drop).map_err(failed)
        };
        self.rename(window, title)?;
        text(AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into(), b"skylight\0Skylight\0")?;
        text(a._GTK_THEME_VARIANT, a.UTF8_STRING, b"dark")?;
        let numbers = |what: Atom, kind: AtomEnum, value: &[u32]| {
            self.conn.change_property32(PropMode::REPLACE, window, what, kind, value).map(drop).map_err(failed)
        };
        numbers(a._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()])?;
        numbers(a.WM_PROTOCOLS, AtomEnum::ATOM, &[a.WM_DELETE_WINDOW])?;
        numbers(a._MOTIF_WM_HINTS, AtomEnum::CARDINAL, &[2, 0, 0, 0, 0])?;
        if helper {
            // No shadow, and in no list of windows.
            numbers(a._GTK_FRAME_EXTENTS, AtomEnum::CARDINAL, &[0; 4])?;
            numbers(a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[a._NET_WM_WINDOW_TYPE_UTILITY])?;
            numbers(a._NET_WM_STATE, AtomEnum::ATOM, &[a._NET_WM_STATE_SKIP_TASKBAR, a._NET_WM_STATE_SKIP_PAGER])?;
        }
        let mut size = x11rb::properties::WmSizeHints::new();
        size.position = Some((x11rb::properties::WmSizeHintsSpecification::UserSpecified, x, y));
        size.min_size = Some((w.into(), h.into()));
        size.max_size = size.min_size;
        size.set_normal_hints(&self.conn, window).map_err(failed)?;
        let hints = x11rb::properties::WmHints { input: Some(true), ..Default::default() };
        hints.set(&self.conn, window).map_err(failed)?;
        Ok(window)
    }

    /// The same for any window, with its way of drawing and its depth.
    pub fn present(
        &self, (window, gc, depth): (Window, Gcontext, u8), pixels: &[u8], width: u16, from: u16, to: u16,
    ) -> Result<()> {
        let row = width as usize * 4;
        // One request has a limit.
        let most = ((self.conn.maximum_request_bytes() - 64) / row).clamp(1, u16::MAX as usize) as u16;
        let mut y = from;
        while y < to {
            let rows = (to - y).min(most);
            let part = &pixels[y as usize * row..(y + rows) as usize * row];
            self.conn
                .put_image(ImageFormat::Z_PIXMAP, window, gc, width, rows, 0, y as i16, 0, depth, part)
                .map_err(failed)?;
            y += rows;
        }
        self.conn.flush().map_err(failed)
    }
}

/// Text on the clipboard. Asked for over a line of its own, so nothing meant
/// for the island gets lost while waiting for the answer.
pub fn clipboard(_: u32) -> Option<String> {
    let (conn, number) = x11rb::connect(None).ok()?;
    let screen = &conn.setup().roots[number];
    let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
    let window = conn.generate_id().ok()?;
    conn.create_window(0, window, screen.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new()).ok()?;
    conn.convert_selection(window, atoms.CLIPBOARD, atoms.UTF8_STRING, atoms.SKYLIGHT, x11rb::CURRENT_TIME).ok()?;
    conn.flush().ok()?;
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_millis(400) {
        match conn.poll_for_event().ok()? {
            Some(x11rb::protocol::Event::SelectionNotify(e)) => {
                // Without an owner, or if it has no text.
                if e.property == x11rb::NONE {
                    return None;
                }
                let read = conn.get_property(true, window, atoms.SKYLIGHT, AtomEnum::ANY, 0, 1 << 20).ok()?.reply().ok()?;
                return String::from_utf8(read.value).ok().filter(|_| read.type_ == atoms.UTF8_STRING);
            }
            _ => std::thread::sleep(std::time::Duration::from_millis(4)),
        }
    }
    None
}

/// Puts text on the clipboard.
pub fn copy(owner: u32, text: &str) {
    clips::put(owner, &clips::What::Text(text.into()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_that_only_touch_are_not_in_the_way() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let island = r(700, 8, 1200, 45);
        assert!(meets(&r(0, 32, 1920, 1080), &island));
        assert!(!meets(&r(0, 45, 1920, 1080), &island));
        assert!(!meets(&r(1200, 0, 1920, 1080), &island));
    }
}
