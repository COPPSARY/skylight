//! Native Wayland layer-shell surface (`zwlr_layer_shell_v1`) for the island.
//! Used on compositors that advertise it (Hyprland, Sway, Niri, River, labwc),
//! but not on KDE Plasma, so the island sits above every workspace without
//! XWayland, compositor window blur, or taskbar entries.
//!
//! The surface only exists while the island is shown. One that was unmapped or
//! closed has to be set up from the start, so a new one is made each time.
//!
//! Files and links dragged to and from the island go through Wayland here, as
//! no X window is on screen for them.
//!
//! Sizes and places given to and by this module are in the pixels that X counts
//! in, as everywhere else. The desktop counts in its own, which differ on a
//! scaled screen where X programs draw at full size.

use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wayland_client::backend::WaylandError;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_data_device, wl_data_device_manager, wl_data_offer, wl_data_source, wl_output,
    wl_pointer, wl_region, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{delegate_noop, event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

/// How long an app gets to hand over what was dropped, and the most taken.
const ANSWER: Duration = Duration::from_secs(2);
const LARGE: usize = 1 << 28;

/// What the desktop tells about the pointer and about drags.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerEvent {
    Enter(f32, f32),
    Leave,
    Motion(f32, f32),
    Button { button: u32, pressed: bool },
    Scroll { sideways: bool, delta: f32 },
    /// Something the island takes is dragged above its surface.
    Dragged(f32, f32),
    Hovered(f32, f32),
    /// It left again without being dropped.
    Left,
    /// It was let go. `drop_here` says what becomes of it.
    Dropped,
    /// What was dragged out of the island has been let go.
    Carried,
}

/// What something dragged is offered as, by name.
pub type Offers = Vec<(String, Vec<u8>)>;

thread_local! {
    /// Whether this thread's island is a layer surface.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// What should be dragged out of it, until the window takes it up.
    static PENDING: RefCell<Option<Offers>> = const { RefCell::new(None) };
}

pub fn active() -> bool {
    ACTIVE.get()
}

/// Asks for `offers` to be dragged out of the island.
pub fn offer(offers: Offers) {
    PENDING.set(Some(offers));
}

pub fn pending() -> Option<Offers> {
    PENDING.take()
}

/// Shared-memory pixel buffer backing the layer surface (ARGB8888 / BGRA bytes).
struct ShmBuffer {
    file: OwnedFd,
    ptr: *mut u8,
    len: usize,
    width: u32,
    height: u32,
    pool: wl_shm_pool::WlShmPool,
    buffer: wl_buffer::WlBuffer,
}

impl ShmBuffer {
    fn create(shm: &wl_shm::WlShm, qh: &QueueHandle<State>, width: u32, height: u32) -> Option<Self> {
        let width = width.max(1);
        let height = height.max(1);
        let stride = width.checked_mul(4)?;
        let len = (stride as usize).checked_mul(height as usize)?;
        let name = c"skylight-wl-shm";
        let fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        let file = unsafe { OwnedFd::from_raw_fd(fd) };
        if unsafe { libc::ftruncate(file.as_raw_fd(), len as libc::off_t) } != 0 {
            return None;
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return None;
        }
        let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
        let buffer = pool.create_buffer(0, width as i32, height as i32, stride as i32, wl_shm::Format::Argb8888, qh, ());
        Some(Self { file, ptr: ptr.cast::<u8>(), len, width, height, pool, buffer })
    }

    fn write_rows(&mut self, pixels: &[u8], width: u16, from: u16, to: u16) {
        let src_row = width as usize * 4;
        let dst_row = self.width as usize * 4;
        let copy_row = src_row.min(dst_row);
        let max_y = (to as usize).min(self.height as usize);
        for y in (from as usize)..max_y {
            let src_off = y * src_row;
            if src_off + copy_row > pixels.len() {
                break;
            }
            unsafe {
                std::ptr::copy_nonoverlapping(
                    pixels.as_ptr().add(src_off),
                    self.ptr.add(y * dst_row),
                    copy_row,
                );
            }
        }
    }
}

impl Drop for ShmBuffer {
    fn drop(&mut self) {
        self.buffer.destroy();
        self.pool.destroy();
        unsafe {
            libc::munmap(self.ptr.cast(), self.len);
        }
        let _ = &self.file;
    }
}

/// What is known of something dragged by another app.
#[derive(Default)]
struct Offered(Mutex<(Vec<String>, bool)>);

impl Offered {
    fn has(&self, kind: &str) -> bool {
        self.0.lock().unwrap().0.iter().any(|k| k == kind)
    }

    /// Whether the desktop agreed to a copy, without which it is not finished.
    fn agreed(&self) -> bool {
        self.0.lock().unwrap().1
    }
}

/// A screen: where it begins from the left and how wide it is, once known.
struct Screen {
    global: u32,
    output: wl_output::WlOutput,
    left: Option<i32>,
    width: Option<i32>,
}

#[derive(Default)]
struct State {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    seat: Option<wl_seat::WlSeat>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    manager: Option<wl_data_device_manager::WlDataDeviceManager>,
    viewporter: Option<wp_viewporter::WpViewporter>,
    namer: Option<zxdg_output_manager_v1::ZxdgOutputManagerV1>,
    pointer: Option<wl_pointer::WlPointer>,
    screens: Vec<Screen>,
    screens_changed: bool,
    unplugged: bool,
    ready: bool,
    configured: bool,
    closed: bool,
    events: Vec<PointerEvent>,
    /// The pointer is over the surface.
    inside: bool,
    pending_scroll: (f64, f64),
    has_scroll: bool,
    /// The last press, without which nothing can be dragged out.
    pressed: Option<u32>,
    /// Dragged above the island now, if the island takes it.
    guest: Option<wl_data_offer::WlDataOffer>,
    /// The same, if it does not. It only has to be destroyed when it leaves.
    passing: Option<wl_data_offer::WlDataOffer>,
    /// Let go above the island and not looked at yet.
    landed: Option<wl_data_offer::WlDataOffer>,
    /// What the island drags out now, and whether it was let go.
    carried: Option<(wl_data_source::WlDataSource, bool)>,
}

impl State {
    fn flush_scroll(&mut self) {
        if !self.has_scroll {
            return;
        }
        self.has_scroll = false;
        let (dx, dy) = std::mem::take(&mut self.pending_scroll);
        if dy != 0.0 {
            // Wayland positive Y is down; Windows/Skylight positive is up.
            self.events.push(PointerEvent::Scroll { sideways: false, delta: (-dy * 8.0) as f32 });
        }
        if dx != 0.0 {
            self.events.push(PointerEvent::Scroll { sideways: true, delta: (dx * 8.0) as f32 });
        }
    }

    /// Tells once that the drag out of the island is over.
    fn let_go(&mut self) {
        if let Some((_, over)) = &mut self.carried {
            if !std::mem::replace(over, true) {
                self.events.push(PointerEvent::Carried);
            }
        }
    }

    fn end_carry(&mut self) {
        self.let_go();
        if let Some((source, _)) = self.carried.take() {
            source.destroy();
        }
    }

    fn name_screen(&self, screen: &wl_output::WlOutput, qh: &QueueHandle<Self>) {
        if let Some(namer) = &self.namer {
            namer.get_xdg_output(screen, qh, screen.clone());
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { name, interface, version } => match interface.as_str() {
                "wl_compositor" => state.compositor = Some(registry.bind(name, version.min(5), qh, ())),
                "wl_shm" => state.shm = Some(registry.bind(name, 1, qh, ())),
                "wl_seat" => state.seat = Some(registry.bind(name, version.min(5), qh, ())),
                "wl_data_device_manager" => state.manager = Some(registry.bind(name, version.min(3), qh, ())),
                "wp_viewporter" => state.viewporter = Some(registry.bind(name, 1, qh, ())),
                "zxdg_output_manager_v1" => state.namer = Some(registry.bind(name, version.min(3), qh, ())),
                "wl_output" => {
                    let output: wl_output::WlOutput = registry.bind(name, version.min(2), qh, ());
                    // Those there at the start are named once all are known.
                    if state.ready {
                        state.name_screen(&output, qh);
                    }
                    state.screens.push(Screen { global: name, output, left: None, width: None });
                    state.screens_changed = true;
                }
                "zwlr_layer_shell_v1" => state.layer_shell = Some(registry.bind(name, version.min(4), qh, ())),
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => {
                let before = state.screens.len();
                state.screens.retain(|s| s.global != name);
                if before != state.screens.len() {
                    (state.screens_changed, state.unplugged) = (true, true);
                }
            }
            _ => {}
        }
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_region::WlRegion);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore wl_output::WlOutput);
delegate_noop!(State: ignore wl_data_device_manager::WlDataDeviceManager);
delegate_noop!(State: ignore wp_viewporter::WpViewporter);
delegate_noop!(State: ignore wp_viewport::WpViewport);
delegate_noop!(State: ignore zxdg_output_manager_v1::ZxdgOutputManagerV1);
delegate_noop!(State: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, wl_output::WlOutput> for State {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        output: &wl_output::WlOutput,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(screen) = state.screens.iter_mut().find(|s| s.output == *output) else { return };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, .. } => screen.left = Some(x),
            zxdg_output_v1::Event::LogicalSize { width, .. } => screen.width = Some(width),
            _ => return,
        }
        state.screens_changed = true;
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event {
            if caps.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { surface_x, surface_y, .. } => {
                state.inside = true;
                state.events.push(PointerEvent::Enter(surface_x as f32, surface_y as f32));
            }
            wl_pointer::Event::Leave { .. } => {
                state.inside = false;
                state.events.push(PointerEvent::Leave);
            }
            wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                state.events.push(PointerEvent::Motion(surface_x as f32, surface_y as f32));
            }
            wl_pointer::Event::Button { serial, button, state: btn, .. } => {
                let pressed = matches!(btn, WEnum::Value(wl_pointer::ButtonState::Pressed));
                state.events.push(PointerEvent::Button { button, pressed });
                if pressed {
                    state.pressed = Some(serial);
                } else if matches!(state.carried, Some((_, false))) {
                    // The desktop keeps the release to itself while it drags. One
                    // that arrives means that it never began to. After a drop the
                    // other app may still be reading, and is left to it.
                    state.end_carry();
                }
            }
            wl_pointer::Event::Axis { axis, value, .. } => {
                state.has_scroll = true;
                match axis {
                    WEnum::Value(wl_pointer::Axis::VerticalScroll) => state.pending_scroll.1 += value,
                    WEnum::Value(wl_pointer::Axis::HorizontalScroll) => state.pending_scroll.0 += value,
                    _ => {}
                }
            }
            wl_pointer::Event::Frame => {
                state.flush_scroll();
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Enter { serial, x, y, id: Some(offer), .. } => {
                let kinds = offer.data::<Offered>();
                // What the island drags out itself is not taken back.
                let kind = kinds.filter(|_| state.carried.is_none()).and_then(|k| {
                    k.0.lock().unwrap().0.iter().find(|kind| crate::catch::wants(kind)).cloned()
                });
                offer.accept(serial, kind.clone());
                if kind.is_none() {
                    state.passing = Some(offer);
                    return;
                }
                if offer.version() >= 3 {
                    let copy = wl_data_device_manager::DndAction::Copy;
                    offer.set_actions(copy, copy);
                }
                state.guest = Some(offer);
                state.events.push(PointerEvent::Dragged(x as f32, y as f32));
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if state.guest.is_some() {
                    state.events.push(PointerEvent::Hovered(x as f32, y as f32));
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(offer) = state.passing.take() {
                    offer.destroy();
                }
                if let Some(offer) = state.guest.take() {
                    offer.destroy();
                    state.events.push(PointerEvent::Left);
                }
            }
            wl_data_device::Event::Drop => {
                if let Some(offer) = state.guest.take() {
                    state.landed = Some(offer);
                    state.events.push(PointerEvent::Dropped);
                }
            }
            // The clipboard is read through X.
            wl_data_device::Event::Selection { id: Some(offer) } => offer.destroy(),
            _ => {}
        }
    }

    event_created_child!(State, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, Offered::default()),
    ]);
}

impl Dispatch<wl_data_offer::WlDataOffer, Offered> for State {
    fn event(
        _: &mut Self,
        _: &wl_data_offer::WlDataOffer,
        event: wl_data_offer::Event,
        offered: &Offered,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_offer::Event::Offer { mime_type } => offered.0.lock().unwrap().0.push(mime_type),
            wl_data_offer::Event::Action { dnd_action: WEnum::Value(action) } => {
                offered.0.lock().unwrap().1 = !action.is_empty();
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_data_source::WlDataSource, Arc<Offers>> for State {
    fn event(
        state: &mut Self,
        _: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        offers: &Arc<Offers>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let offers = offers.clone();
                // The other app reads at its own pace.
                std::thread::spawn(move || {
                    if let Some((_, bytes)) = offers.iter().find(|o| o.0 == mime_type) {
                        let _ = std::fs::File::from(fd).write_all(bytes);
                    }
                });
            }
            // It still has to be handed over.
            wl_data_source::Event::DndDropPerformed => state.let_go(),
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => state.end_carry(),
            _ => {}
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        state: &mut Self,
        surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                surface.ack_configure(serial);
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.closed = true;
            }
            _ => {}
        }
    }
}

/// How many of X's pixels make one of the desktop's: how wide X says all screens
/// are, over how wide the desktop says they are.
fn ratio(x_width: u32, screens: impl Iterator<Item = (i32, i32)>) -> f32 {
    let span = screens.fold(None, |all: Option<(i32, i32)>, (left, width)| {
        let (from, to) = all.unwrap_or((left, left + width));
        Some((from.min(left), to.max(left + width)))
    });
    let ratio = span.filter(|(from, to)| to > from).map_or(1.0, |(from, to)| x_width as f32 / (to - from) as f32);
    // Rounding leaves it a little off on a screen that is not scaled.
    if (ratio - 1.0).abs() < 0.02 { 1.0 } else { ratio.clamp(0.5, 4.0) }
}

/// A rectangle in X's pixels as the whole pixels of the desktop that cover it.
fn shrunk((x, y, width, height): (i32, i32, i32, i32), ratio: f32) -> (i32, i32, i32, i32) {
    let (left, top) = ((x as f32 / ratio).floor() as i32, (y as f32 / ratio).floor() as i32);
    let right = ((x + width) as f32 / ratio).ceil() as i32;
    let bottom = ((y + height) as f32 / ratio).ceil() as i32;
    (left, top, right - left, bottom - top)
}

struct Shell {
    surface: wl_surface::WlSurface,
    layer: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    viewport: Option<wp_viewport::WpViewport>,
}

/// One transparent `zwlr_layer_shell_v1` overlay surface anchored to the top
/// center of the active output.
pub struct LayerWindow {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    layer_shell: zwlr_layer_shell_v1::ZwlrLayerShellV1,
    device: Option<wl_data_device::WlDataDevice>,
    shell: Option<Shell>,
    buffer: Option<ShmBuffer>,
    /// Size of the picture, and how wide X says all screens are.
    size: (u32, u32),
    x_width: u32,
    /// The part that takes the mouse.
    input: (i32, i32, i32, i32),
    shown: bool,
}

impl LayerWindow {
    /// Connects to the desktop if `WAYLAND_DISPLAY` is set and it advertises
    /// `zwlr_layer_shell_v1`. Nothing is on screen until `show`.
    pub fn open(width: u32, height: u32, x_width: u32) -> Option<Self> {
        if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty()) {
            return None;
        }
        let conn = Connection::connect_to_env().ok()?;
        let display = conn.display();
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let mut state = State::default();
        let _registry = display.get_registry(&qh, ());
        queue.roundtrip(&mut state).ok()?;
        for screen in &state.screens {
            state.name_screen(&screen.output, &qh);
        }
        state.ready = true;
        // Again, so that what the seat has and how large the screens are arrive.
        queue.roundtrip(&mut state).ok()?;

        let compositor = state.compositor.clone()?;
        let shm = state.shm.clone()?;
        let layer_shell = state.layer_shell.clone()?;
        let device = state.manager.as_ref().zip(state.seat.as_ref()).map(|(m, seat)| m.get_data_device(seat, &qh, ()));
        state.screens_changed = false;
        ACTIVE.set(true);
        Some(Self {
            conn,
            queue,
            state,
            compositor,
            shm,
            layer_shell,
            device,
            shell: None,
            buffer: None,
            size: (width.max(1), height.max(1)),
            x_width,
            input: (0, 0, 0, 0),
            shown: false,
        })
    }

    /// Raw file descriptor of the Wayland connection, for `ppoll`.
    pub fn fd(&self) -> RawFd {
        self.conn.as_fd().as_raw_fd()
    }

    fn ratio(&self) -> f32 {
        if self.state.viewporter.is_none() {
            return 1.0;
        }
        ratio(self.x_width, self.state.screens.iter().filter_map(|s| s.left.zip(s.width)))
    }

    /// Tells the surface its size, and the desktop how much to shrink the picture.
    fn measure(&self) {
        let Some(shell) = &self.shell else { return };
        let ratio = self.ratio();
        let (_, _, width, height) = shrunk((0, 0, self.size.0 as i32, self.size.1 as i32), ratio);
        shell.layer.set_size(width.max(1) as u32, height.max(1) as u32);
        if let Some(viewport) = &shell.viewport {
            viewport.set_destination(width.max(1), height.max(1));
        }
    }

    fn region(&self) {
        let Some(shell) = &self.shell else { return };
        let region = self.compositor.create_region(&self.queue.handle(), ());
        let (x, y, width, height) = self.input;
        if width > 0 && height > 0 {
            let (x, y, width, height) = shrunk((x, y, width, height), self.ratio());
            region.add(x, y, width, height);
        }
        shell.surface.set_input_region(Some(&region));
        region.destroy();
    }

    /// Makes the surface and puts the picture on it.
    fn create(&mut self) {
        if self.shell.is_some() || !self.shown {
            return;
        }
        let qh = self.queue.handle();
        let surface = self.compositor.create_surface(&qh, ());
        let layer = self.layer_shell.get_layer_surface(
            &surface,
            None,
            zwlr_layer_shell_v1::Layer::Overlay,
            "skylight".to_string(),
            &qh,
            (),
        );
        layer.set_anchor(zwlr_layer_surface_v1::Anchor::Top);
        // `-1` ignores compositor reserved margins so the top-edge reveal strip
        // sits at screen y = 0 instead of below a panel inset.
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
        let viewport = self.state.viewporter.as_ref().map(|v| v.get_viewport(&surface, &qh, ()));
        self.shell = Some(Shell { surface, layer, viewport });
        self.measure();
        self.region();
        (self.state.configured, self.state.closed) = (false, false);
        if let Some(shell) = &self.shell {
            shell.surface.commit();
        }
        // No picture may be attached before the desktop has answered.
        for _ in 0..3 {
            if self.queue.roundtrip(&mut self.state).is_err() || self.state.configured || self.state.closed {
                break;
            }
        }
        if !self.state.configured || self.state.closed {
            self.state.closed = false;
            return self.destroy();
        }
        if self.buffer.is_none() {
            self.buffer = ShmBuffer::create(&self.shm, &qh, self.size.0, self.size.1);
        }
        self.attach(0, self.size.1);
    }

    fn destroy(&mut self) {
        if let Some(shell) = self.shell.take() {
            if let Some(viewport) = shell.viewport {
                viewport.destroy();
            }
            shell.layer.destroy();
            shell.surface.destroy();
        }
        // Nothing is said of a pointer that was over a surface that is gone.
        if std::mem::take(&mut self.state.inside) {
            self.state.events.push(PointerEvent::Leave);
        }
    }

    /// Something was already read and waits to be taken by `dispatch`.
    pub fn waiting(&self) -> bool {
        !self.state.events.is_empty()
    }

    /// Shows rows `from..to` of the picture as it is now.
    fn attach(&self, from: u32, to: u32) {
        let (Some(shell), Some(buffer)) = (&self.shell, &self.buffer) else { return };
        shell.surface.attach(Some(&buffer.buffer), 0, 0);
        shell.surface.damage_buffer(0, from as i32, buffer.width as i32, to.saturating_sub(from).max(1) as i32);
        shell.surface.commit();
    }

    /// The new size takes hold with the next picture.
    pub fn resize(&mut self, width: u32, height: u32, x_width: u32) {
        let size = (width.max(1), height.max(1));
        if size == self.size && x_width == self.x_width {
            return;
        }
        if size != self.size {
            self.buffer = None;
        }
        (self.size, self.x_width) = (size, x_width);
        self.measure();
        self.region();
        let _ = self.conn.flush();
    }

    /// Limits pointer input to `(x, y, width, height)` of the picture. An empty
    /// rect lets every click pass through.
    pub fn set_input_region(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.input = (x, y, width, height);
        self.region();
        if let Some(shell) = &self.shell {
            shell.surface.commit();
        }
        let _ = self.conn.flush();
    }

    pub fn show(&mut self, show: bool) {
        if self.shown == show {
            return;
        }
        self.shown = show;
        if show {
            self.create();
        } else {
            self.destroy();
        }
        let _ = self.conn.flush();
    }

    /// Copies rows `from..to` (BGRA) of the picture `pixels` into the shared
    /// memory and shows them.
    pub fn present(&mut self, pixels: &[u8], width: u16, from: u16, to: u16) {
        let fresh = self.buffer.as_ref().is_none_or(|b| b.width != u32::from(width));
        if fresh {
            self.buffer = ShmBuffer::create(&self.shm, &self.queue.handle(), u32::from(width), self.size.1);
        }
        let Some(buffer) = self.buffer.as_mut() else { return };
        // A new one is empty, and `pixels` holds all of the picture.
        let (from, to) = if fresh { (0, buffer.height.min(u32::from(u16::MAX)) as u16) } else { (from, to) };
        buffer.write_rows(pixels, width, from, to);
        self.attach(u32::from(from), u32::from(to));
        let _ = self.conn.flush();
    }

    /// Reads what the desktop sent, without waiting. Err when it is gone.
    fn hear(&mut self) -> Result<(), ()> {
        self.queue.dispatch_pending(&mut self.state).map_err(drop)?;
        let _ = self.conn.flush();
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(()),
            }
        }
        self.queue.dispatch_pending(&mut self.state).map_err(drop)?;
        self.conn.protocol_error().map_or(Ok(()), |_| Err(()))
    }

    /// Dispatches pending Wayland events without blocking and returns pointer
    /// events. None when the connection is lost, and this is of no more use.
    pub fn dispatch(&mut self) -> Option<Vec<PointerEvent>> {
        self.hear().ok()?;
        // The desktop took it away, or a screen was unplugged, which not every
        // desktop says for the surfaces that were on it. It may have been ours.
        if std::mem::take(&mut self.state.closed) | std::mem::take(&mut self.state.unplugged) {
            self.destroy();
            self.create();
        }
        if std::mem::take(&mut self.state.screens_changed) {
            if let Some(shell) = &self.shell {
                self.measure();
                self.region();
                shell.surface.commit();
            } else {
                self.create();
            }
        }
        self.state.flush_scroll();
        let _ = self.conn.flush();
        let ratio = self.ratio();
        let grown = |x: f32, y: f32| (x * ratio, y * ratio);
        let events = std::mem::take(&mut self.state.events).into_iter().map(|event| match event {
            PointerEvent::Enter(x, y) => PointerEvent::Enter(grown(x, y).0, grown(x, y).1),
            PointerEvent::Motion(x, y) => PointerEvent::Motion(grown(x, y).0, grown(x, y).1),
            PointerEvent::Dragged(x, y) => PointerEvent::Dragged(grown(x, y).0, grown(x, y).1),
            PointerEvent::Hovered(x, y) => PointerEvent::Hovered(grown(x, y).0, grown(x, y).1),
            other => other,
        });
        Some(events.collect())
    }

    /// Takes or refuses what was let go above the island. What is taken arrives
    /// as news of the shelf. False if there is nothing to wait for.
    pub fn drop_here(&mut self, wanted: bool) -> bool {
        let Some(offer) = self.state.landed.take() else { return false };
        if !wanted {
            offer.destroy();
            let _ = self.conn.flush();
            return false;
        }
        let conn = self.conn.clone();
        std::thread::spawn(move || {
            let Some(offered) = offer.data::<Offered>() else { return };
            let things = crate::catch::taken(|kind| offered.has(kind), |kind| receive(&conn, &offer, kind));
            if offer.version() >= 3 && offered.agreed() && things.is_some() {
                offer.finish();
            }
            offer.destroy();
            let _ = conn.flush();
            crate::catch::landed(things);
        });
        true
    }

    /// Drags `offers` out of the island, while the button is held. False if that
    /// cannot be done.
    pub fn carry(&mut self, offers: Offers) -> bool {
        let (Some(device), Some(shell), Some(serial)) = (&self.device, &self.shell, self.state.pressed) else {
            return false;
        };
        // One that was never finished is over now.
        self.state.end_carry();
        let Some(manager) = &self.state.manager else { return false };
        let offers = Arc::new(offers);
        let source = manager.create_data_source(&self.queue.handle(), offers.clone());
        for (kind, _) in offers.iter() {
            source.offer(kind.clone());
        }
        if source.version() >= 3 {
            source.set_actions(wl_data_device_manager::DndAction::Copy);
        }
        device.start_drag(Some(&source), &shell.surface, None, serial);
        self.state.carried = Some((source, false));
        let _ = self.conn.flush();
        true
    }
}

/// Asks the app that dragged `offer` for it as `kind`.
fn receive(conn: &Connection, offer: &wl_data_offer::WlDataOffer, kind: &str) -> Option<Vec<u8>> {
    let mut ends = [0; 2];
    if unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return None;
    }
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
    offer.receive(kind.to_string(), write.as_fd());
    conn.flush().ok()?;
    drop(write);
    let (mut read, mut all, mut part) = (std::fs::File::from(read), vec![], [0u8; 65536]);
    let until = Instant::now() + ANSWER;
    loop {
        let left = until.checked_duration_since(Instant::now())?;
        let mut waits = libc::pollfd { fd: read.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut waits, 1, left.as_millis() as i32) } <= 0 {
            return None;
        }
        match read.read(&mut part).ok()? {
            0 => return Some(all),
            n if all.len() + n <= LARGE => all.extend_from_slice(&part[..n]),
            _ => return None,
        }
    }
}

impl Drop for LayerWindow {
    fn drop(&mut self) {
        ACTIVE.set(false);
        self.destroy();
        let _ = self.conn.flush();
    }
}

/// Converts a Linux evdev mouse button code to Skylight's `(button, pressed)` meaning.
/// Returns `Some(right)` where `false` is left click and `true` is right click.
pub fn button_kind(code: u32) -> Option<bool> {
    match code {
        0x110 => Some(false), // BTN_LEFT
        0x111 => Some(true),  // BTN_RIGHT
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evdev_buttons_map() {
        assert_eq!(button_kind(0x110), Some(false));
        assert_eq!(button_kind(0x111), Some(true));
        assert_eq!(button_kind(0x112), None);
    }

    #[test]
    fn scaled_screens_are_measured() {
        // Not scaled, or X programs are scaled by the desktop with the rest.
        assert_eq!(ratio(1920, [(0, 1920)].into_iter()), 1.0);
        // X programs draw at full size.
        assert_eq!(ratio(3840, [(0, 1920)].into_iter()), 2.0);
        assert_eq!(ratio(3200, [(1280, 1280), (0, 1280)].into_iter()), 1.25);
        assert_eq!(ratio(1920, [].into_iter()), 1.0);
        assert_eq!(shrunk((10, 3, 101, 7), 2.0), (5, 1, 51, 4));
        assert_eq!(shrunk((10, 3, 101, 7), 1.0), (10, 3, 101, 7));
    }
}
