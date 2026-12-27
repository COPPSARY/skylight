//! Windows tells a window of ours whenever something was copied. It lives on a
//! thread of its own, as the app that offers it may take long to hand it over.

use super::{picture, tell, wanted, What};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::Duration;
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STATFLAG_NONAME};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const LOOKS: Option<Duration> = None;

pub fn look() {}

const DIB: u32 = 8;
const UNICODE_TEXT: u32 = 13;
const FILES: u32 = 15;
/// Larger pictures are not even read, in bytes before they are packed.
const RAW: usize = 256 * 1024 * 1024;

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(owner: *mut c_void) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn GetClipboardData(format: u32) -> *mut c_void;
    fn SetClipboardData(format: u32, block: *mut c_void) -> *mut c_void;
    fn IsClipboardFormatAvailable(format: u32) -> i32;
    fn RegisterClipboardFormatW(name: PCWSTR) -> u32;
    fn AddClipboardFormatListener(window: *mut c_void) -> i32;
    fn RemoveClipboardFormatListener(window: *mut c_void) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, size: usize) -> *mut c_void;
    fn GlobalLock(block: *mut c_void) -> *mut u8;
    fn GlobalUnlock(block: *mut c_void) -> i32;
    fn GlobalSize(block: *mut c_void) -> usize;
    fn GlobalFree(block: *mut c_void) -> *mut c_void;
}

/// The number Windows has for a format with a name.
pub fn named(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

/// Memory that can be handed to Windows. Null when there is none.
pub fn block(bytes: &[u8]) -> HGLOBAL {
    const MOVEABLE: u32 = 2;
    unsafe {
        let block = GlobalAlloc(MOVEABLE, bytes.len().max(1));
        let to = if block.is_null() { std::ptr::null_mut() } else { GlobalLock(block) };
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
            GlobalUnlock(block);
        }
        HGLOBAL(block)
    }
}

pub fn free(block: HGLOBAL) {
    unsafe { GlobalFree(block.0) };
}

/// What is in memory that Windows gave, if it is no larger than `most`.
pub fn read(block: HGLOBAL, most: usize) -> Option<Vec<u8>> {
    if block.0.is_null() {
        return None;
    }
    unsafe {
        let (size, from) = (GlobalSize(block.0), GlobalLock(block.0));
        if from.is_null() {
            return None;
        }
        let bytes = (size <= most).then(|| std::slice::from_raw_parts(from, size).to_vec());
        GlobalUnlock(block.0);
        bytes
    }
}

/// The clipboard, open for as long as this lives.
struct Open;

impl Open {
    /// Another program may have it open, though never for long.
    fn new(owner: HWND) -> Option<Self> {
        for turn in 0..10 {
            if turn > 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            if unsafe { OpenClipboard(owner.0) } != 0 {
                return Some(Self);
            }
        }
        None
    }

    fn has(&self, format: u32) -> bool {
        unsafe { IsClipboardFormatAvailable(format) != 0 }
    }

    fn get(&self, format: u32, most: usize) -> Option<Vec<u8>> {
        if !self.has(format) {
            return None;
        }
        read(HGLOBAL(unsafe { GetClipboardData(format) }), most)
    }

    /// Whether whoever copied this asked for it not to be kept, as password
    /// managers do.
    fn secret(&self) -> bool {
        let marked = [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")];
        if marked.into_iter().any(|name| self.has(named(name))) {
            return true;
        }
        let history = named(w!("CanIncludeInClipboardHistory"));
        // Marked, but not to be read, it is better left alone.
        self.has(history) && self.get(history, 64).is_none_or(|v| v.iter().take(4).all(|b| *b == 0))
    }

    /// The best of what is offered. Files are not for this list.
    fn take(&self) -> Option<Found> {
        if self.secret() || self.has(FILES) {
            return None;
        }
        // Tables and documents come as a picture too.
        if let Some(bytes) = self.get(UNICODE_TEXT, super::TEXT * 2 + 2) {
            return Some(Found::Text(text(&bytes)));
        }
        if self.has(UNICODE_TEXT) {
            return None;
        }
        let png = self.get(named(w!("PNG")), super::PNG).filter(|png| picture::png(png).is_some());
        png.map(|png| Found::Png(cut(png))).or_else(|| self.get(DIB, RAW).map(Found::Dib))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

enum Found {
    Text(String),
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

/// A PNG without what comes after its end, as memory may be a little larger than
/// what is in it. The same picture would look like another one.
fn cut(mut png: Vec<u8>) -> Vec<u8> {
    const END: &[u8] = b"IEND\xaeB`\x82";
    if let Some(at) = png.windows(END.len()).rposition(|w| w == END) {
        png.truncate(at + END.len());
    }
    png
}

/// UTF-16 up to the zero that ends it, which may be missing.
fn text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// The thread that listens now, or 0.
static THREAD: AtomicU32 = AtomicU32::new(0);

pub fn watch(turn: u32) {
    crate::sources::work("clips", move || {
        picture::prepare();
        let _ = listen(turn);
    });
}

pub fn unwatch() {
    let thread = THREAD.swap(0, SeqCst);
    if thread != 0 {
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

fn listen(turn: u32) -> Result<()> {
    unsafe {
        // Never shown, and there only to be told.
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None,
        )?;
        let mut m = MSG::default();
        // Makes the queue that `unwatch` posts to.
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), SeqCst);
        AddClipboardFormatListener(window.0);
        while wanted(turn) && GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message != WM_CLIPBOARDUPDATE {
                DispatchMessageW(&m);
                continue;
            }
            if !wanted(turn) {
                break;
            }
            // Closed again before anything slow is done with it.
            let found = Open::new(window).and_then(|board| board.take());
            let what = match found {
                Some(Found::Text(text)) => Some(What::Text(text.into())),
                Some(Found::Png(png)) => Some(What::Picture(png.into())),
                Some(Found::Dib(dib)) => pack(&dib).map(|png| What::Picture(png.into())),
                None => None,
            };
            if let Some(what) = what {
                tell(turn, what);
            }
        }
        RemoveClipboardFormatListener(window.0);
        let _ = DestroyWindow(window);
        Ok(())
    }
}

/// A picture as the clipboard has it, made into the file it lacks a start of.
fn bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let long = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let (head, bits, packing, used) = (long(0)?, long(12)? >> 16, long(16)?, long(32)?);
    if head < 40 {
        return None;
    }
    // Only the oldest kind of header has the masks behind it.
    let masks = match (head, packing) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let colours = if used == 0 && bits <= 8 { 1 << bits } else { used.min(256) };
    let start = head.checked_add(14 + masks + colours * 4)?;
    let size = u32::try_from(dib.len()).ok()?.checked_add(14)?;
    if start >= size {
        return None;
    }
    let mut file = b"BM".to_vec();
    file.reserve(dib.len() + 12);
    for v in [size, 0, start] {
        file.extend(v.to_le_bytes());
    }
    file.extend(dib);
    Some(file)
}

/// The same picture as a PNG.
fn pack(dib: &[u8]) -> Option<Vec<u8>> {
    let file = bmp(dib)?;
    let write = || -> Result<Vec<u8>> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            // The bytes outlive the stream, which ends here.
            let from = wic.CreateStream()?;
            from.InitializeFromMemory(&file)?;
            let frame = wic.CreateDecoderFromStream(&from, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
            let to = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&to, WICBitmapEncoderNoCache)?;
            let mut page = None;
            encoder.CreateNewFrame(&mut page, std::ptr::null_mut())?;
            let page = page.ok_or_else(windows::core::Error::empty)?;
            page.Initialize(None)?;
            page.WriteSource(&frame.cast::<IWICBitmapSource>()?, std::ptr::null())?;
            page.Commit()?;
            encoder.Commit()?;
            let mut about = Default::default();
            to.Stat(&mut about, STATFLAG_NONAME)?;
            let mut bytes = read(GetHGlobalFromStream(&to)?, usize::MAX).unwrap_or_default();
            // The memory may be larger than what was written.
            bytes.truncate(about.cbSize as usize);
            Ok(bytes)
        }
    };
    write().ok().filter(|png| !png.is_empty())
}

/// A picture as the clipboard has it, on white where it can be seen through,
/// as most programs know nothing of that.
pub fn unpack(png: &[u8]) -> Option<Vec<u8>> {
    let (pixels, (w, h)) = picture::whole(png)?;
    let mut dib = Vec::with_capacity(40 + pixels.len());
    for v in [40, w, h, 1 | 32 << 16, 0, pixels.len() as u32, 0, 0, 0, 0] {
        dib.extend(v.to_le_bytes());
    }
    // From the bottom up.
    for row in pixels.chunks_exact((w * 4).max(4) as usize).rev() {
        for p in row.as_chunks::<4>().0 {
            let white = 255 - p[3];
            dib.extend([p[0].saturating_add(white), p[1].saturating_add(white), p[2].saturating_add(white), 255]);
        }
    }
    Some(dib)
}

/// All the ways to say what this is, the best first.
pub fn formats(what: &What) -> Vec<(u32, Vec<u8>)> {
    match what {
        What::Text(text) => {
            vec![(UNICODE_TEXT, text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect())]
        }
        What::Picture(png) => {
            let mut all = vec![(named(w!("PNG")), png.to_vec())];
            all.extend(unpack(png).map(|dib| (DIB, dib)));
            all
        }
    }
}

pub fn put(owner: HWND, what: &What) {
    let all = formats(what);
    let Some(_open) = Open::new(owner) else { return };
    unsafe { EmptyClipboard() };
    for (format, bytes) in all {
        let block = block(&bytes);
        // From then on it belongs to Windows.
        if !block.0.is_null() && unsafe { SetClipboardData(format, block.0) }.is_null() {
            free(block);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_ends_where_it_says() {
        let logo = include_bytes!("../../../../../examples/plugins/hello/logo.png");
        assert_eq!(cut([&logo[..], &[0; 9]].concat()), logo);
        assert_eq!(cut(logo.to_vec()), logo);
        assert_eq!(cut(vec![1, 2]), [1, 2]);
    }

    /// Two by two dots: red and green over blue and white.
    fn dib(head: &[u32]) -> Vec<u8> {
        let mut dib: Vec<u8> = head.iter().flat_map(|v| v.to_le_bytes()).collect();
        dib.extend([255, 0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 0, 0]);
        dib
    }

    #[test]
    fn a_copied_picture_becomes_a_png_and_back() {
        picture::prepare();
        let plain = dib(&[40, 2, 2, 1 | 32 << 16, 0, 16, 0, 0, 0, 0]);
        let masks = dib(&[40, 2, 2, 1 | 32 << 16, 3, 16, 0, 0, 0, 0, 0xff0000, 0xff00, 0xff]);
        for dib in [plain, masks] {
            let png = pack(&dib).unwrap();
            assert_eq!(picture::png(&png), Some((2, 2)));
            let (pixels, _) = picture::whole(&png).unwrap();
            assert_eq!(pixels, [0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255]);
            let again = unpack(&png).unwrap();
            assert_eq!(picture::whole(&pack(&again).unwrap()).unwrap().0, pixels);
        }
    }

    #[test]
    fn a_broken_picture_is_left_alone() {
        let whole = dib(&[40, 2, 2, 1 | 32 << 16, 0, 16, 0, 0, 0, 0]);
        for bad in [&[][..], &whole[..20], &whole[..40], &[0; 60], &[255; 60]] {
            assert!(bmp(bad).is_none(), "{} bytes", bad.len());
        }
    }

    #[test]
    fn text_ends_at_its_zero_or_with_the_memory() {
        let units = |t: &str| t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        assert_eq!(text(&units("a\u{1f642}\0rest")), "a\u{1f642}");
        assert_eq!(text(&units("open")), "open");
        let [(format, bytes)] = &formats(&What::Text("\u{1794} b".into()))[..] else { panic!() };
        assert_eq!((*format, text(bytes).as_str()), (UNICODE_TEXT, "\u{1794} b"));
    }

    /// Only where nobody is at work, as it takes over the clipboard.
    #[test]
    fn what_is_put_there_is_found_again_unless_it_is_secret() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        picture::prepare();
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None,
            )
        }
        .unwrap();
        let take = || Open::new(window).unwrap().take();
        put(window, &What::Text("one\r\ntwo".into()));
        assert!(matches!(take(), Some(Found::Text(t)) if t == "one\r\ntwo"));
        let png = pack(&dib(&[40, 2, 2, 1 | 32 << 16, 0, 16, 0, 0, 0, 0])).unwrap();
        put(window, &What::Picture(png.clone().into()));
        assert!(matches!(take(), Some(Found::Png(p)) if p == png));
        let marks = [
            (w!("ExcludeClipboardContentFromMonitorProcessing"), 1u32), (w!("Clipboard Viewer Ignore"), 1),
            (w!("CanIncludeInClipboardHistory"), 0),
        ];
        for (mark, value) in marks {
            put(window, &What::Text("secret".into()));
            let open = Open::new(window).unwrap();
            assert!(open.take().is_some());
            unsafe { SetClipboardData(named(mark), block(&value.to_le_bytes()).0) };
            assert!(open.take().is_none());
        }
        let _ = unsafe { DestroyWindow(window) };
    }
}
