//! Pictures of the windows below the island or the settings, each taken by
//! itself. So their own window is never in them, and need not be hidden from screenshots.

use super::Pane;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{factory, w, Interface, Result};
use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::*;

const KIND: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
/// Pictures grow in steps, not with every frame of an opening island.
const STEP: i32 = 512;
/// Behind the bar alone they need not even be that high.
const LOW: i32 = 128;
/// Rows that come over from the graphics card at a time.
const ROWS: usize = 128;
/// How often to look for the first picture of a window, a few ms apart.
const TRIES: u32 = 20;
/// Pictures of a window come no more often than this, where Windows can do that.
const APART: Duration = Duration::from_millis(16);
/// Even if Windows says that nothing changed here, this often it is not believed.
const DOUBT: Duration = Duration::from_secs(2);
/// More windows than this are not looked at, should they change places meanwhile.
const WINDOWS: usize = 4000;
/// How many looks a picture may stay empty.
const EMPTY: u32 = 12;

/// Whether this Windows can do it without a coloured frame around the windows.
pub fn possible() -> bool {
    let quiet = ApiInformation::IsPropertyPresent(
        &"Windows.Graphics.Capture.GraphicsCaptureSession".into(), &"IsBorderRequired".into(),
    );
    quiet.unwrap_or(false) && GraphicsCaptureSession::IsSupported().unwrap_or(false)
}

/// Called whenever a window that is looked at has changed, on a thread of Windows.
pub type Bell = Arc<dyn Fn() + Send + Sync>;

pub struct Below {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    shared: IDirect3DDevice,
    /// Windows looked at, or None for one that cannot be.
    open: Vec<(Place, Option<Eye>)>,
    /// Area looked at last.
    area: RECT,
    /// Looks left until there has to be something everywhere.
    empty: u32,
    card: bool,
    /// Whose glass it is for. Only what is below that window counts.
    pane: Pane,
    /// Only every so many pixels are taken, across and down.
    step: usize,
    bell: Bell,
    /// Where pictures wait on their way from the graphics card, and how wide it is.
    near: Option<(u32, ID3D11Texture2D)>,
}

/// Where a window is, and how solid it is as a whole.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    window: HWND,
    at: RECT,
    solid: u8,
    /// Colour of a backdrop that Windows leaves out of the picture.
    base: Option<[u8; 3]>,
}

/// Looks at one window for as long as it is below the island.
struct Eye {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    /// Only this much from its top left corner is copied.
    size: SizeInt32,
    /// Its top left corner on the screen.
    at: (i32, i32),
    /// When a part was last read.
    read: Instant,
    /// How often it may still wait for its first picture.
    tries: u32,
    /// Newest picture. Windows makes no others while this and the next wait.
    frame: Option<Direct3D11CaptureFrame>,
    /// Part of it that was read last.
    part: Option<(RECT, Vec<u8>)>,
}

impl Below {
    /// The driver of a graphics card takes some 45 MB, so without `card` Windows
    /// brings the pictures over by itself.
    pub fn new(card: bool, pane: Pane, step: usize, bell: Bell) -> Result<Self> {
        let open = |kind| unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None, kind, HMODULE::default(),
                // Threads of the driver would only wait for each other here.
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                None, D3D11_SDK_VERSION,
                Some(&mut device), None, Some(&mut context),
            )?;
            Ok::<_, windows::core::Error>(device.zip(context))
        };
        // Some computers have no graphics card that can.
        let kinds = if card { [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] } else { [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] };
        let (device, context) = open(kinds[0]).or_else(|_| open(kinds[1]))?.ok_or(E_FAIL)?;
        let shared = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }.cast()?;
        Ok(Self { device, context, shared, open: vec![], area: RECT::default(), empty: EMPTY, card, pane, step, bell, near: None })
    }

    /// Opaque BGRA pixels of an area of the screen, without the island. None if
    /// they are as before. With a step there are fewer, rounded up. An error if some
    /// of it cannot be seen without a card.
    pub fn look(&mut self, area: RECT) -> Result<Option<Vec<u8>>> {
        // Only as far down as the last time, as those further down were covered.
        let same = area == self.area && !self.open.is_empty()
            && windows(area, self.pane).map(Some).chain(std::iter::repeat(None)).zip(&self.open).all(|(now, was)| now == Some(was.0));
        // The first picture of a window can come before what is in it.
        let waits = (1..EMPTY).contains(&self.empty);
        let mut news = !same || waits;
        for eye in self.open.iter_mut().filter_map(|o| o.1.as_mut()) {
            news |= eye.next(area);
            if waits {
                eye.part = None;
            }
        }
        if !news {
            return Ok(None);
        }
        self.area = area;
        let step = self.step;
        let (w, h) = (((area.right - area.left) as usize).div_ceil(step), ((area.bottom - area.top) as usize).div_ceil(step));
        let mut all = vec![0; w * h * 4];
        let mut old = std::mem::take(&mut self.open);
        for now in windows(area, self.pane) {
            let place = now.at;
            let size = reach(area, place);
            let known = old.iter().position(|o| o.0.window == now.window).map(|i| old.swap_remove(i).1);
            let mut eye = match known {
                Some(eye) if eye.as_ref().is_none_or(|e| fits(e.size, size)) => eye,
                _ => Eye::open(&self.shared, now.window, size, &self.bell).ok(),
            };
            if let Some(eye) = &mut eye {
                eye.at = (place.left, place.top);
                eye.next(area);
                let from = RECT {
                    left: (area.left - place.left).max(0),
                    top: (area.top - place.top).max(0),
                    right: area.right.min(place.right) - place.left,
                    bottom: area.bottom.min(place.bottom) - place.top,
                };
                if let Some((from, pixels)) = eye.read(&self.device, &self.context, from, step, &mut self.near)? {
                    let at = (from.left + place.left - area.left, from.top + place.top - area.top);
                    let wide = ((from.right - from.left) as usize).div_ceil(step);
                    under(&mut all, w, pixels, wide, (at.0 as usize / step, at.1 as usize / step), (now.solid, now.base));
                }
            }
            self.open.push((now, eye));
            // What is further down is covered.
            if all.iter().skip(3).step_by(4).all(|a| *a == 255) {
                break;
            }
        }
        // Only now are the pictures of those that are gone given back.
        if !old.is_empty() || !same {
            drop(old);
            unsafe { self.context.Flush() };
        }
        // The desktop is below everything, so there are no gaps.
        if all.iter().skip(3).step_by(4).all(|a| *a == 255) {
            self.empty = EMPTY;
        } else if self.empty > 0 {
            self.empty -= 1;
            if self.empty == 0 && !self.card {
                return Err(E_FAIL.into());
            }
        }
        Ok(Some(all))
    }
}

/// How far into a window the area goes, from its top left corner.
fn reach(area: RECT, place: RECT) -> SizeInt32 {
    let up = |v: i32| (v.max(1) + STEP - 1) / STEP * STEP;
    let tall = area.bottom.min(place.bottom) - place.top;
    SizeInt32 {
        Width: up(area.right.min(place.right) - place.left),
        Height: if tall <= LOW { LOW } else { up(tall) },
    }
}

/// Whether pictures of one size do for another. If not there are new ones: with
/// more room, the old ones would get nothing until the window changes, and what is
/// further down would show through. Far too large they only take memory.
fn fits(has: SizeInt32, needs: SizeInt32) -> bool {
    let all = |s: SizeInt32| s.Width as i64 * s.Height as i64;
    needs.Width <= has.Width && needs.Height <= has.Height && all(has) < all(needs) * 4
}

impl Eye {
    fn open(shared: &IDirect3DDevice, window: HWND, size: SizeInt32, bell: &Bell) -> Result<Self> {
        let item: GraphicsCaptureItem =
            unsafe { factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(window)? };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(shared, KIND, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        let bell = bell.clone();
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| { bell(); Ok(()) }))?;
        let me = Self { pool, session, size, at: (0, 0), read: Instant::now(), tries: TRIES, frame: None, part: None };
        me.session.SetIsBorderRequired(false)?;
        me.session.SetIsCursorCaptureEnabled(false)?;
        // Newer versions of Windows only.
        let _ = me.session.SetMinUpdateInterval(APART.try_into().unwrap_or_default());
        me.session.StartCapture()?;
        Ok(me)
    }

    /// Takes the newest picture. True if it differs in the area.
    fn next(&mut self, area: RECT) -> bool {
        loop {
            let mut new = false;
            while let Ok(frame) = self.pool.TryGetNextFrame() {
                if self.part.is_none() || self.read.elapsed() > DOUBT || self.touches(&frame, area) {
                    self.part = None;
                    new = true;
                }
                self.frame = Some(frame);
            }
            if self.frame.is_some() || self.tries == 0 {
                return new;
            }
            self.tries -= 1;
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }

    /// Whether what changed in a picture reaches into the area. Older versions of
    /// Windows do not tell.
    fn touches(&self, frame: &Direct3D11CaptureFrame, area: RECT) -> bool {
        let Ok(parts) = frame.DirtyRegions() else { return true };
        (&parts).into_iter().any(|p| {
            let (left, top) = (self.at.0 + p.X, self.at.1 + p.Y);
            left < area.right && left + p.Width > area.left && top < area.bottom && top + p.Height > area.top
        })
    }

    /// Pixels of a part of the window, and which part it was.
    fn read(
        &mut self, device: &ID3D11Device, context: &ID3D11DeviceContext, want: RECT, step: usize, near: &mut Option<(u32, ID3D11Texture2D)>,
    ) -> Result<Option<(RECT, &[u8])>> {
        if let (Some(frame), false) = (&self.frame, self.part.as_ref().is_some_and(|p| p.0 == want)) {
            let real = frame.ContentSize()?;
            let part = RECT {
                right: want.right.min(real.Width).min(self.size.Width),
                bottom: want.bottom.min(real.Height).min(self.size.Height),
                ..want
            };
            // It may be shrinking right now.
            if part.right <= part.left || part.bottom <= part.top {
                return Ok(None);
            }
            let picture: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
            self.read = Instant::now();
            self.part = Some((part, copy(device, context, &picture, part, step, near)?));
        }
        Ok(self.part.as_ref().map(|(part, pixels)| (*part, pixels.as_slice())))
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Brings a part of a picture over from the graphics card, a few rows at a time.
fn copy(
    device: &ID3D11Device, context: &ID3D11DeviceContext, from: &ID3D11Texture2D, part: RECT, step: usize,
    near: &mut Option<(u32, ID3D11Texture2D)>,
) -> Result<Vec<u8>> {
    let (w, h) = ((part.right - part.left) as u32, (part.bottom - part.top) as u32);
    let what = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: ROWS as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_STAGING,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..Default::default()
    };
    let mut pixels = Vec::with_capacity((w as usize).div_ceil(step) * (h as usize).div_ceil(step) * 4);
    unsafe {
        if near.as_ref().is_none_or(|n| n.0 < w) {
            let mut new = None;
            device.CreateTexture2D(&what, None, Some(&mut new))?;
            *near = new.map(|new| (w, new));
        }
        let near = &near.as_ref().ok_or(E_FAIL)?.1;
        // Whole steps, so that the rows left out stay the same ones.
        let rows = ROWS / step * step;
        for top in (0..h as usize).step_by(rows) {
            let tall = rows.min(h as usize - top);
            let area = D3D11_BOX {
                left: part.left as u32, top: part.top as u32 + top as u32, front: 0,
                right: part.right as u32, bottom: part.top as u32 + (top + tall) as u32, back: 1,
            };
            context.CopySubresourceRegion(near, 0, 0, 0, 0, from, 0, Some(&area));
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(near, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            for y in (0..tall).step_by(step) {
                let row = (map.pData as *const u8).add(y * map.RowPitch as usize);
                let row = std::slice::from_raw_parts(row, w as usize * 4);
                if step == 1 {
                    pixels.extend_from_slice(row);
                } else {
                    pixels.extend(row.as_chunks::<4>().0.iter().step_by(step).flatten());
                }
            }
            context.Unmap(near, 0);
        }
    }
    Ok(pixels)
}

/// Puts a picture below what is there already. Both are premultiplied. Where it
/// is see-through, `base` shows if there is one, and not what is further down.
fn under(all: &mut [u8], w: usize, part: &[u8], pw: usize, (x, y): (usize, usize), (solid, base): (u8, Option<[u8; 3]>)) {
    // Rounded up twice, it can be one too wide.
    let room = pw.min(w.saturating_sub(x));
    for (n, row) in part.chunks_exact(pw * 4).enumerate() {
        let from = ((y + n) * w + x) * 4;
        let Some(to) = all.get_mut(from..from + room * 4) else { return };
        for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(row.as_chunks::<4>().0) {
            let mut from = *from;
            if let (Some(base), true) = (base, from[3] < 255) {
                let left = 255 - from[3] as u32;
                (0..3).for_each(|c| from[c] = (from[c] as u32 + base[c] as u32 * left / 255).min(255) as u8);
                from[3] = 255;
            }
            // Nearly always, and much faster.
            if to[3] == 0 && solid == 255 {
                *to = from;
                continue;
            }
            let room = (255 - to[3] as u32) * solid as u32;
            if room > 0 {
                (0..4).for_each(|c| to[c] = (to[c] as u32 + from[c] as u32 * room / (255 * 255)).min(255) as u8);
            }
        }
    }
}

/// Windows below the island that reach into the area. The top one is first, and
/// the desktop last.
fn windows(area: RECT, pane: Pane) -> impl Iterator<Item = Place> {
    // The shadow of the settings is the lowest part of them.
    let own = match pane { Pane::Island => w!("SkylightVisual"), Pane::Settings => w!("SkylightSettingsShadow") };
    let (own, input) = unsafe { (FindWindowW(own, None).ok(), FindWindowW(w!("SkylightInput"), None).ok()) };
    let first = unsafe { own.map_or_else(|| GetTopWindow(None), |w| GetWindow(w, GW_HWNDNEXT)) }.ok();
    std::iter::successors(first, |w| unsafe { GetWindow(*w, GW_HWNDNEXT) }.ok())
        .take(WINDOWS)
        .filter(move |w| Some(*w) != input)
        .filter_map(move |w| unsafe { place(w, area) })
}

/// Says where a window is, if it can be seen in the area.
unsafe fn place(window: HWND, area: RECT) -> Option<Place> {
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        let (mut cloaked, mut at, mut hidden) = (0u32, RECT::default(), 0);
        let apart = |at: &RECT| at.left >= area.right || at.right <= area.left || at.top >= area.bottom || at.bottom <= area.top;
        // This has the shadow as well, and is much cheaper to ask for.
        if GetWindowRect(window, &mut at).is_ok() && apart(&at) {
            return None;
        }
        DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut at as *mut _ as _, size_of::<RECT>() as u32).ok()?;
        if apart(&at) || at.left >= at.right || at.top >= at.bottom {
            return None;
        }
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, size_of::<u32>() as u32);
        // Some windows do not want to be in pictures either.
        let _ = GetWindowDisplayAffinity(window, &mut hidden);
        // Pictures leave out that a window is see-through as a whole.
        let (mut solid, mut how) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        let _ = GetLayeredWindowAttributes(window, None, Some(&mut solid), Some(&mut how));
        if !how.contains(LWA_ALPHA) {
            solid = 255;
        }
        (cloaked == 0 && solid > 0 && hidden != WDA_EXCLUDEFROMCAPTURE.0).then(|| Place { window, at, solid, base: base(window) })
    }
}

/// The Explorer and others have a backdrop made of the wallpaper or of what is
/// behind them, and pictures of them have a hole there. The real colour is close
/// to that of the window without it.
unsafe fn base(window: HWND) -> Option<[u8; 3]> {
    let ask = |what| {
        let mut value = 0i32;
        let done = unsafe { DwmGetWindowAttribute(window, what, &mut value as *mut _ as _, size_of::<i32>() as u32) };
        done.ok().map(|_| value)
    };
    let kind = DWM_SYSTEMBACKDROP_TYPE(ask(DWMWA_SYSTEMBACKDROP_TYPE)?);
    let filled = [DWMSBT_MAINWINDOW, DWMSBT_TRANSIENTWINDOW, DWMSBT_TABBEDWINDOW].contains(&kind);
    let dark = ask(DWMWA_USE_IMMERSIVE_DARK_MODE).unwrap_or(0) != 0;
    filled.then_some(if dark { [32; 3] } else { [243; 3] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_no_larger_than_they_have_to_be() {
        let on = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        let (window, bar, card) = (on(0, 0, 2560, 1600), on(665, 0, 1895, 103), on(665, 0, 1895, 700));
        let (low, high) = (reach(bar, window), reach(card, window));
        assert_eq!(((low.Width, low.Height), (high.Width, high.Height)), ((2048, 128), (2048, 1024)));
        assert!(fits(low, low) && fits(high, high));
        assert!(!fits(low, high), "too small for a card");
        assert!(!fits(high, low), "far too large for the bar");
        assert!(fits(high, reach(on(665, 0, 1895, 400), window)), "from card to card it stays");
    }

    #[test]
    fn what_is_further_down_shows_only_through_gaps() {
        // Three pixels: covered, half covered and free.
        let mut all = [[9, 9, 9, 255], [100, 0, 0, 128], [0; 4]].concat();
        under(&mut all, 3, &[200, 200, 200, 255].repeat(3), 3, (0, 0), (255, None));
        assert_eq!(all, [[9, 9, 9, 255], [199, 99, 99, 255], [200, 200, 200, 255]].concat());
        // A smaller one, in the second row of two.
        let mut all = vec![0; 2 * 2 * 4];
        under(&mut all, 2, &[1, 2, 3, 255], 1, (1, 1), (255, None));
        assert_eq!(all, [[0; 4], [0; 4], [0; 4], [1, 2, 3, 255]].concat());
        // A window that is see-through as a whole.
        let mut all = vec![0; 4];
        under(&mut all, 1, &[0, 0, 200, 255], 1, (0, 0), (51, None));
        assert_eq!(all, [0, 0, 40, 51]);
        // One that is too wide does not go on in the next row.
        let mut all = vec![0; 2 * 2 * 4];
        under(&mut all, 2, &[7, 7, 7, 255].repeat(2), 2, (1, 0), (255, None));
        assert_eq!(all, [[0; 4], [7, 7, 7, 255], [0; 4], [0; 4]].concat());
        // A hole in the picture of a window with a backdrop, and half of one.
        let mut all = vec![0; 8];
        under(&mut all, 2, &[0, 0, 0, 0, 100, 0, 0, 128], 2, (0, 0), (255, Some([32; 3])));
        assert_eq!(all, [32, 32, 32, 255, 115, 15, 15, 255]);
    }

    #[test]
    fn pictures_grow_in_steps() {
        let area = RECT { left: 100, top: 0, right: 900, bottom: 80 };
        let size = |place| { let s = reach(area, place); (s.Width, s.Height) };
        assert_eq!(size(RECT { left: 0, top: 0, right: 2560, bottom: 1600 }), (1024, 128));
        assert_eq!(size(RECT { left: 50, top: 60, right: 200, bottom: 90 }), (512, 128));
        // The area reaches further down into one that starts above the screen.
        assert_eq!(size(RECT { left: 0, top: -100, right: 2560, bottom: 1600 }), (1024, 512));
    }

    /// Needs a desktop, so only by hand.
    #[test]
    #[ignore]
    fn the_desktop_can_be_seen() {
        assert!(possible());
        let mut below = Below::new(false, Pane::Island, 1, Arc::new(|| {})).unwrap();
        let area = RECT { left: 100, top: 0, right: 900, bottom: 80 };
        for area in [area, RECT { bottom: 700, ..area }] {
            let all = below.look(area).unwrap().unwrap();
            assert!(all.iter().skip(3).step_by(4).all(|a| *a == 255));
        }
    }

    /// Windows makes no new picture of a window in which nothing changes, only
    /// because more of it is asked for. A white one below must not show through.
    #[test]
    #[ignore]
    fn a_still_window_is_seen_when_the_island_grows() {
        // Threads of Windows still need it when this one ends.
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        // Above all others but an island that runs, which looks only below itself.
        let top = unsafe { FindWindowW(w!("SkylightVisual"), None) }.unwrap_or(HWND_TOPMOST);
        let open = |kind| unsafe {
            let (style, more) = (WS_POPUP | WS_VISIBLE | WINDOW_STYLE(kind), WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST);
            let window = CreateWindowExW(more, w!("STATIC"), None, style, 300, 300, 800, 1000, None, None, None, None).unwrap();
            SetWindowPos(window, Some(top), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap();
            window
        };
        // SS_WHITERECT and SS_BLACKRECT.
        let two = [open(6), open(4)];
        for window in two {
            let mut m = MSG::default();
            while unsafe { PeekMessageW(&mut m, Some(window), 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
        }
        let mut below = Below::new(false, Pane::Island, 1, Arc::new(|| {})).unwrap();
        let mut white = |bottom| {
            let mut last = vec![];
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(30));
                if let Some(new) = below.look(RECT { left: 620, top: 620, right: 1080, bottom }).unwrap() {
                    last = new;
                }
            }
            last.as_chunks::<4>().0.iter().filter(|p| p[0] > 200).count()
        };
        let seen = [white(700), white(1250)];
        two.iter().for_each(|w| unsafe { DestroyWindow(*w) }.unwrap());
        assert_eq!(seen, [0, 0]);
    }
}
