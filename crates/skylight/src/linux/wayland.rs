//! Native Wayland layer-shell surface (`zwlr_layer_shell_v1`) for the island.
//! Used on compositors that advertise it (Hyprland, Sway, Niri, River, labwc)
//! so the island sits above every workspace without XWayland, compositor window
//! blur, or taskbar entries.

use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd, RawFd};
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_output, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

/// Pointer input from the Wayland compositor, in surface-local DIPs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerEvent {
    Enter(f32, f32),
    Leave,
    Motion(f32, f32),
    Button { button: u32, pressed: bool },
    Scroll { sideways: bool, delta: f32 },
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

struct State {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    seat: Option<wl_seat::WlSeat>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    pointer: Option<wl_pointer::WlPointer>,
    configured: bool,
    closed: bool,
    scale: i32,
    events: Vec<PointerEvent>,
    pending_scroll: (f64, f64),
    has_scroll: bool,
}

impl State {
    fn new() -> Self {
        Self {
            compositor: None,
            shm: None,
            seat: None,
            layer_shell: None,
            pointer: None,
            configured: false,
            closed: false,
            scale: 1,
            events: Vec::new(),
            pending_scroll: (0.0, 0.0),
            has_scroll: false,
        }
    }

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
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor = Some(registry.bind(name, version.min(5), qh, ()));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "wl_seat" => {
                    state.seat = Some(registry.bind(name, version.min(5), qh, ()));
                }
                "wl_output" => {
                    let _: wl_output::WlOutput = registry.bind(name, version.min(2), qh, ());
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell = Some(registry.bind(name, version.min(4), qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for State {
    fn event(_: &mut Self, _: &wl_compositor::WlCompositor, _: wl_compositor::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_surface::WlSurface, ()> for State {
    fn event(_: &mut Self, _: &wl_surface::WlSurface, _: wl_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_region::WlRegion, ()> for State {
    fn event(_: &mut Self, _: &wl_region::WlRegion, _: wl_region::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_shm::WlShm, ()> for State {
    fn event(_: &mut Self, _: &wl_shm::WlShm, _: wl_shm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for State {
    fn event(_: &mut Self, _: &wl_shm_pool::WlShmPool, _: wl_shm_pool::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_buffer::WlBuffer, ()> for State {
    fn event(_: &mut Self, _: &wl_buffer::WlBuffer, _: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(state: &mut Self, _: &wl_output::WlOutput, event: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Scale { factor } = event {
            state.scale = factor.max(1);
        }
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
                state.events.push(PointerEvent::Enter(surface_x as f32, surface_y as f32));
            }
            wl_pointer::Event::Leave { .. } => {
                state.events.push(PointerEvent::Leave);
            }
            wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                state.events.push(PointerEvent::Motion(surface_x as f32, surface_y as f32));
            }
            wl_pointer::Event::Button { button, state: btn, .. } => {
                let pressed = matches!(btn, WEnum::Value(wl_pointer::ButtonState::Pressed));
                state.events.push(PointerEvent::Button { button, pressed });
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

impl Dispatch<zwlr_layer_shell_v1::ZwlrLayerShellV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &zwlr_layer_shell_v1::ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {}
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

/// One transparent `zwlr_layer_shell_v1` overlay surface anchored to the top
/// center of the active output.
pub struct LayerWindow {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    surface: wl_surface::WlSurface,
    layer: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    shm: wl_shm::WlShm,
    compositor: wl_compositor::WlCompositor,
    buffer: Option<ShmBuffer>,
    size: (u32, u32),
    shown: bool,
    margin_top: i32,
}

impl LayerWindow {
    /// Opens a native Wayland layer-shell surface if `WAYLAND_DISPLAY` is set
    /// and the compositor advertises `zwlr_layer_shell_v1`.
    pub fn open(width: u32, height: u32, margin_top: i32) -> Option<Self> {
        if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty()) {
            return None;
        }
        let conn = Connection::connect_to_env().ok()?;
        let display = conn.display();
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let mut state = State::new();
        let _registry = display.get_registry(&qh, ());
        queue.roundtrip(&mut state).ok()?;
        // Second roundtrip so `wl_seat` capabilities and `wl_output` scale arrive.
        queue.roundtrip(&mut state).ok()?;

        let compositor = state.compositor.clone()?;
        let shm = state.shm.clone()?;
        let shell = state.layer_shell.clone()?;

        let surface = compositor.create_surface(&qh, ());
        let layer = shell.get_layer_surface(
            &surface,
            None,
            zwlr_layer_shell_v1::Layer::Overlay,
            "skylight".to_string(),
            &qh,
            (),
        );
        layer.set_anchor(zwlr_layer_surface_v1::Anchor::Top);
        layer.set_size(width.max(1), height.max(1));
        // `-1` ignores compositor reserved margins so the top-edge reveal strip
        // sits at screen y = 0 instead of below a panel inset.
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
        layer.set_margin(margin_top, 0, 0, 0);

        // Start click-through until `set_input_region` says otherwise.
        let empty = compositor.create_region(&qh, ());
        surface.set_input_region(Some(&empty));
        empty.destroy();

        surface.commit();
        queue.roundtrip(&mut state).ok()?;

        if !state.configured {
            return None;
        }

        let buffer = ShmBuffer::create(&shm, &qh, width, height);
        Some(Self {
            conn,
            queue,
            state,
            surface,
            layer,
            shm,
            compositor,
            buffer,
            size: (width.max(1), height.max(1)),
            shown: false,
            margin_top,
        })
    }

    /// Raw file descriptor of the Wayland connection, for `ppoll`.
    pub fn fd(&self) -> RawFd {
        self.conn.as_fd().as_raw_fd()
    }

    pub fn resize(&mut self, width: u32, height: u32, margin_top: i32) {
        let size = (width.max(1), height.max(1));
        if size == self.size && margin_top == self.margin_top {
            return;
        }
        self.size = size;
        self.margin_top = margin_top;
        self.layer.set_size(size.0, size.1);
        self.layer.set_margin(margin_top, 0, 0, 0);
        let qh = self.queue.handle();
        self.buffer = ShmBuffer::create(&self.shm, &qh, size.0, size.1);
        self.surface.commit();
        let _ = self.conn.flush();
    }

    /// Limits pointer input to `(x, y, width, height)` in surface pixels.
    /// An empty rect lets every click pass through.
    pub fn set_input_region(&mut self, x: i32, y: i32, width: i32, height: i32) {
        let qh = self.queue.handle();
        let region = self.compositor.create_region(&qh, ());
        if width > 0 && height > 0 {
            region.add(x, y, width, height);
        }
        self.surface.set_input_region(Some(&region));
        region.destroy();
        self.surface.commit();
        let _ = self.conn.flush();
    }

    pub fn show(&mut self, show: bool) {
        if self.shown == show {
            return;
        }
        self.shown = show;
        if show {
            if let Some(buf) = &self.buffer {
                self.surface.attach(Some(&buf.buffer), 0, 0);
                self.surface.damage_buffer(0, 0, self.size.0 as i32, self.size.1 as i32);
            }
        } else {
            self.surface.attach(None, 0, 0);
        }
        self.surface.commit();
        let _ = self.conn.flush();
    }

    /// Copies rows `from..to` (BGRA) into the shared-memory buffer and commits.
    pub fn present(&mut self, pixels: &[u8], width: u16, from: u16, to: u16) {
        if self.buffer.is_none() {
            let qh = self.queue.handle();
            self.buffer = ShmBuffer::create(&self.shm, &qh, self.size.0, self.size.1);
        }
        let Some(buf) = self.buffer.as_mut() else { return };
        if buf.width != u32::from(width) {
            let qh = self.queue.handle();
            self.buffer = ShmBuffer::create(&self.shm, &qh, u32::from(width), self.size.1);
            if self.buffer.is_none() {
                return;
            }
        }
        let buf = self.buffer.as_mut().unwrap();
        buf.write_rows(pixels, width, from, to);
        if self.shown {
            self.surface.attach(Some(&buf.buffer), 0, 0);
            let h = to.saturating_sub(from).max(1) as i32;
            self.surface.damage_buffer(0, from as i32, buf.width as i32, h);
            self.surface.commit();
        }
        let _ = self.conn.flush();
    }

    /// Dispatches pending Wayland events without blocking and returns pointer events.
    pub fn dispatch(&mut self) -> Vec<PointerEvent> {
        if self.state.closed {
            return Vec::new();
        }
        let _ = self.conn.flush();
        if let Some(guard) = self.queue.prepare_read() {
            let _ = guard.read();
        }
        let _ = self.queue.dispatch_pending(&mut self.state);
        self.state.flush_scroll();
        std::mem::take(&mut self.state.events)
    }
}

impl Drop for LayerWindow {
    fn drop(&mut self) {
        self.layer.destroy();
        self.surface.destroy();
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
}
