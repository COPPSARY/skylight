//! Notices files and links that are dragged anywhere, and files that are copied,
//! and takes what is dropped on the island.

use crate::drag::{file, set};
use crate::sources::clips::os::{block, free, named, read};
use crate::sources::shelf::{News, Thing, LONG};
use crate::sources::favicon;
use crate::sources::{post, Event};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{implement, w, Error, Ref, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Side of the probe, in pixels.
const PROBE: i32 = 64;
/// How long it waits to be entered.
const PATIENCE: Duration = Duration::from_millis(600);
/// Timers of the probe.
const FOLLOW: usize = 1;
const COPIED: usize = 2;
/// The clipboard's numbers for a list of files, and for text.
const FILES: u32 = 15;
const TEXT: u32 = 13;

#[link(name = "user32")]
unsafe extern "system" {
    fn AddClipboardFormatListener(window: *mut c_void) -> i32;
    fn RemoveClipboardFormatListener(window: *mut c_void) -> i32;
}

/// Something is being dragged.
#[derive(Clone, Copy)]
struct Haul {
    since: Instant,
    /// Whether the island opens for it, once that is known.
    wanted: Option<bool>,
}

struct Net {
    /// An invisible target below the pointer, as only a target may ask what is
    /// dragged. It is there for a moment at the start of a drag.
    probe: HWND,
    input: HWND,
    hook: HWINEVENTHOOK,
    copies: bool,
}

thread_local! {
    static NET: RefCell<Option<Net>> = const { RefCell::new(None) };
    static HAUL: Cell<Option<Haul>> = const { Cell::new(None) };
    /// The island itself is what drags.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Starts to notice files. `copies` also follows the clipboard.
pub fn start(input: HWND, copies: bool) -> Result<()> {
    stop();
    unsafe {
        OleInitialize(None)?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        // Fails when it is there from before, which is fine.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: w!("SkylightProbe"), ..Default::default() });
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
        let probe = CreateWindowExW(style, w!("SkylightProbe"), None, WS_POPUP, 0, 0, PROBE, PROBE, None, None, Some(instance), None)?;
        // Alpha 1 is invisible, but still there for the pointer.
        SetLayeredWindowAttributes(probe, COLORREF(0), 1, LWA_ALPHA)?;
        RegisterDragDrop(probe, &target(probe, true)?)?;
        RegisterDragDrop(input, &target(input, false)?)?;
        // Whatever app it is, OLE takes the mouse with a window of its own
        // while it drags.
        let hook = SetWinEventHook(EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTUREEND, None, Some(captured), 0, 0, WINEVENT_OUTOFCONTEXT);
        if copies {
            AddClipboardFormatListener(probe.0);
        }
        NET.set(Some(Net { probe, input, hook, copies }));
    }
    Ok(())
}

pub fn stop() {
    HAUL.set(None);
    let Some(net) = NET.take() else { return };
    unsafe {
        let _ = UnhookWinEvent(net.hook);
        if net.copies {
            RemoveClipboardFormatListener(net.probe.0);
        }
        let _ = RevokeDragDrop(net.input);
        let _ = RevokeDragDrop(net.probe);
        let _ = DestroyWindow(net.probe);
        OleUninitialize();
    }
}

/// Runs a drag of the island's own, which is not for the shelf.
pub fn aside<R>(run: impl FnOnce() -> R) -> R {
    BUSY.set(true);
    let done = run();
    BUSY.set(false);
    done
}

fn probe() -> Option<HWND> {
    NET.with_borrow(|n| n.as_ref().map(|n| n.probe))
}

fn hide() {
    if let Some(probe) = probe() {
        let _ = unsafe { ShowWindow(probe, SW_HIDE) };
    }
}

fn follow(probe: HWND) {
    let mut at = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut at);
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let _ = SetWindowPos(probe, Some(HWND_TOPMOST), at.x - PROBE / 2, at.y - PROBE / 2, PROBE, PROBE, flags);
    }
}

unsafe extern "system" fn captured(_: HWINEVENTHOOK, what: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut name = [0u16; 32];
    let long = unsafe { GetClassNameW(window, &mut name) } as usize;
    if String::from_utf16_lossy(&name[..long]) != "CLIPBRDWNDCLASS" {
        return;
    }
    if what == EVENT_SYSTEM_CAPTUREEND {
        return over();
    }
    if let Some(probe) = probe().filter(|_| !BUSY.get() && HAUL.get().is_none()) {
        HAUL.set(Some(Haul { since: Instant::now(), wanted: None }));
        follow(probe);
        unsafe { SetTimer(Some(probe), FOLLOW, 15, None) };
    }
}

/// The drag ended.
fn over() {
    let Some(haul) = HAUL.take() else { return };
    if let Some(probe) = probe() {
        let _ = unsafe { KillTimer(Some(probe), FOLLOW) };
    }
    hide();
    if haul.wanted == Some(true) {
        post(Event::Shelf(News::Over));
    }
}

/// It is known now what is dragged.
fn learned(wanted: bool) {
    hide();
    // A text is not wanted at first, but it is once it is above the island.
    let Some(haul) = HAUL.get().filter(|h| h.wanted.is_none() || (wanted && h.wanted == Some(false))) else { return };
    HAUL.set(Some(Haul { wanted: Some(wanted), ..haul }));
    if wanted {
        post(Event::Shelf(News::Near));
    }
}

fn tick(probe: HWND) {
    let down = [VK_LBUTTON, VK_RBUTTON].into_iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
    let Some(haul) = HAUL.get().filter(|_| down) else { return over() };
    match haul.wanted {
        None if haul.since.elapsed() > PATIENCE => learned(false),
        None => follow(probe),
        Some(_) => {}
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match (m, w.0) {
        (WM_TIMER, FOLLOW) => tick(h),
        // The app that copies may not be done yet.
        (WM_CLIPBOARDUPDATE, _) => _ = unsafe { SetTimer(Some(h), COPIED, 90, None) },
        (WM_TIMER, COPIED) => {
            let _ = unsafe { KillTimer(Some(h), COPIED) };
            if let Some((paths, cut)) = copied() {
                post(Event::Shelf(News::Copied(paths.into_iter().map(Thing::File).collect(), cut)));
            }
        }
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    }
    LRESULT(0)
}

// What is offered.

const MEMORY: u32 = TYMED_HGLOBAL.0 as u32;
const STREAM: u32 = TYMED_ISTREAM.0 as u32;

fn kind(format: u32, index: i32, tymed: u32) -> FORMATETC {
    FORMATETC { cfFormat: format as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: index, tymed }
}

fn has(data: &IDataObject, format: u32) -> bool {
    // S_FALSE is a no as well.
    let answer = unsafe { data.QueryGetData(&kind(format, -1, MEMORY)) };
    answer == S_OK
}

/// Files that are not on the disk yet, such as a picture from a browser.
fn promised() -> u32 {
    named(w!("FileGroupDescriptorW"))
}

/// What kind of thing is offered.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Files,
    /// Files that are not on the disk yet.
    Promised,
    Link,
    Text,
}

fn kind_of(data: &IDataObject) -> Option<Kind> {
    if has(data, FILES) {
        return Some(Kind::Files);
    }
    // A browser offers a link as a file that leads there too.
    let names = names(data);
    if names.iter().any(|n| !n.to_lowercase().ends_with(".url")) {
        return Some(Kind::Promised);
    }
    if link(data).is_some() {
        return Some(Kind::Link);
    }
    if !names.is_empty() { Some(Kind::Promised) } else { has(data, TEXT).then_some(Kind::Text) }
}

/// Text as Windows has it, up to the zero that ends it.
fn wide(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect();
    String::from_utf16_lossy(&units)
}

fn text(data: &IDataObject, format: u32) -> Option<String> {
    has(data, format).then(|| bytes(data, format, -1)).flatten().map(|b| wide(&b))
}

fn link(data: &IDataObject) -> Option<Thing> {
    // The address, and on the next line what it is called.
    let both = text(data, named(w!("text/x-moz-url"))).unwrap_or_default();
    let mut lines = both.lines();
    let (first, second) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
    let url = text(data, named(w!("UniformResourceLocatorW"))).or_else(|| (!first.is_empty()).then(|| first.into())).or_else(|| text(data, TEXT))?;
    let title = if second.trim().is_empty() { names(data).first().and_then(|n| Some(n.get(..n.len().checked_sub(4)?)?.to_string())).unwrap_or_default() } else { second.into() };
    Thing::link(&url, &title)
}

/// Everything that is offered.
fn take(data: &IDataObject) -> Option<Vec<Thing>> {
    let files = |paths: Vec<PathBuf>| paths.into_iter().map(Thing::File).collect();
    match kind_of(data)? {
        Kind::Files => paths(data).map(files),
        Kind::Promised => receive(data).map(files),
        Kind::Link => link(data).map(|l| vec![l]),
        Kind::Text => {
            let text: String = text(data, TEXT)?.chars().take(LONG).collect();
            (!text.trim().is_empty()).then(|| vec![Thing::Text(text)])
        }
    }
}

/// Marks what the island put on the clipboard itself.
fn mine() -> u32 {
    named(w!("SkylightShelf"))
}

fn effect_format() -> u32 {
    named(w!("Preferred DropEffect"))
}

/// Files that were just copied elsewhere, and whether they were cut.
fn copied() -> Option<(Vec<PathBuf>, bool)> {
    let data = unsafe { OleGetClipboard() }.ok()?;
    let secret = named(w!("ExcludeClipboardContentFromMonitorProcessing"));
    if !has(&data, FILES) || has(&data, mine()) || has(&data, secret) {
        return None;
    }
    let how = bytes(&data, effect_format(), -1).unwrap_or_default();
    Some((paths(&data)?, how.first().is_some_and(|b| u32::from(*b) & DROPEFFECT_MOVE.0 != 0)))
}

fn paths(data: &IDataObject) -> Option<Vec<PathBuf>> {
    unsafe {
        let mut medium = data.GetData(&kind(FILES, -1, MEMORY)).ok()?;
        let list = HDROP(medium.u.hGlobal.0);
        let all: Vec<PathBuf> = (0..DragQueryFileW(list, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(list, i, None) as usize + 1];
                let long = DragQueryFileW(list, i, Some(&mut name)) as usize;
                PathBuf::from(String::from_utf16_lossy(&name[..long]))
            })
            .filter(|p| p.is_absolute())
            .collect();
        ReleaseStgMedium(&mut medium);
        (!all.is_empty()).then_some(all)
    }
}

/// More than this is not taken of a file that only another app has.
const LARGE: usize = 1 << 30;

fn pour(stream: &IStream) -> Option<Vec<u8>> {
    let (mut all, mut part) = (vec![], vec![0u8; 1 << 16]);
    loop {
        let mut got = 0;
        unsafe { stream.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut got)) }.ok().ok()?;
        if got == 0 {
            return Some(all);
        }
        all.extend_from_slice(&part[..got as usize]);
        if all.len() > LARGE {
            return None;
        }
    }
}

fn bytes(data: &IDataObject, format: u32, index: i32) -> Option<Vec<u8>> {
    unsafe {
        let mut medium = data.GetData(&kind(format, index, MEMORY | STREAM)).ok()?;
        let found = if medium.tymed == STREAM {
            (*medium.u.pstm).as_ref().and_then(pour)
        } else {
            read(medium.u.hGlobal, LARGE)
        };
        ReleaseStgMedium(&mut medium);
        found
    }
}

/// Where files are saved that only another app had. Windows clears it.
fn received() -> PathBuf {
    std::env::temp_dir().join("skylight-shelf")
}

/// The name another app gave a file, without anything that leads elsewhere.
fn safe(name: &str) -> String {
    let last = name.rsplit(['\\', '/']).next().unwrap_or_default();
    let odd = |c: char| c.is_control() || "<>:\"|?*".contains(c);
    let clean: String = last.chars().map(|c| if odd(c) { '_' } else { c }).collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() { "File".into() } else { clean.chars().take(150).collect() }
}

/// Size of one entry in a list of promised files.
const EACH: usize = 592;

/// What the promised files are called.
fn names(data: &IDataObject) -> Vec<String> {
    let list = if has(data, promised()) { bytes(data, promised(), -1).unwrap_or_default() } else { vec![] };
    let count = list.first_chunk().map_or(0, |n| u32::from_le_bytes(*n) as usize);
    let entries = list.get(4..).unwrap_or_default().chunks_exact(EACH).take(count);
    entries.map(|e| wide(&e[72..])).collect()
}

fn receive(data: &IDataObject) -> Option<Vec<PathBuf>> {
    /// What says that an entry is a folder.
    const FOLDER: u32 = 0x10;
    let list = bytes(data, promised(), -1)?;
    let long = |at: usize| Some(u32::from_le_bytes(list.get(at..at + 4)?.try_into().ok()?));
    let folder = room()?;
    let mut saved = vec![];
    for i in 0..(long(0)? as usize).min((list.len() - 4) / EACH) {
        let at = 4 + i * EACH;
        let (flags, about) = (long(at)?, long(at + 36)?);
        if flags & FD_ATTRIBUTES.0 as u32 != 0 && about & FOLDER != 0 {
            continue;
        }
        let name = safe(&wide(&list[at + 72..at + EACH]));
        let Some(mut all) = bytes(data, named(w!("FileContents")), i as i32) else { continue };
        // Memory comes in blocks, so its end may not be part of the file.
        if flags & FD_FILESIZE.0 as u32 != 0 && long(at + 64)? == 0 {
            all.truncate(long(at + 68)? as usize);
        }
        saved.extend(put(&folder, &name, &all));
    }
    (!saved.is_empty()).then_some(saved)
}

/// A new folder for each time, so that names can stay as they are.
fn room() -> Option<PathBuf> {
    let folder = received().join(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_nanos().to_string());
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// Writes a new file, and never over another one.
fn put(folder: &Path, name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let mut path = folder.join(name);
    let mut turn = 2;
    while path.exists() {
        path = folder.join(format!("{turn} {name}"));
        turn += 1;
    }
    std::fs::File::create_new(&path).and_then(|mut f| f.write_all(bytes)).ok()?;
    Some(path)
}

// Handing files out.

/// A link or a text as a file: what it is called, and what is in it.
fn as_file(what: &Thing) -> Option<(String, Vec<u8>)> {
    let name = |end: &str| {
        let short: String = safe(&what.name().replace(['/', '\\'], "-")).chars().take(80).collect();
        format!("{}{end}", short.trim_end())
    };
    match what {
        Thing::File(_) => None,
        Thing::Link { url, .. } => Some((name(".url"), format!("[InternetShortcut]\r\nURL={url}\r\n").into_bytes())),
        Thing::Text(text) => Some((name(".txt"), text.clone().into_bytes())),
    }
}

/// All of these in every way another app may want them.
pub fn offer(things: &[Thing]) -> Result<IDataObject> {
    let files: Vec<PathBuf> = things.iter().filter_map(|t| t.path().map(Into::into)).collect();
    if files.len() == things.len() {
        return object(&files);
    }
    if !files.is_empty() {
        // Together with files, the rest are files as well.
        let folder = room().ok_or_else(|| Error::from(ERROR_WRITE_FAULT))?;
        let all: Vec<PathBuf> = things.iter().filter_map(|t| match (t.path(), as_file(t)) {
            (Some(path), _) => Some(path.into()),
            (None, file) => file.and_then(|(name, bytes)| put(&folder, &name, &bytes)),
        }).collect();
        return object(&all);
    }
    let data: IDataObject = unsafe { SHCreateDataObject(None, None, None::<&IDataObject>)? };
    let flat = |text: &str| -> Vec<u8> { text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() };
    let text = things.iter().map(Thing::text).collect::<Vec<_>>().join("\r\n");
    set(&data, TEXT, -1, &flat(&text))?;
    if let [Thing::Link { url, title }] = things {
        set(&data, named(w!("UniformResourceLocatorW")), -1, &flat(url))?;
        let title = if title.is_empty() { favicon::host(url).unwrap_or(url) } else { title };
        set(&data, named(w!("text/x-moz-url")), -1, &flat(&format!("{url}\n{title}")))?;
    }
    // On a folder, a link becomes a file that leads there.
    let shortcuts: Vec<(String, Vec<u8>)> = things.iter().filter(|t| matches!(t, Thing::Link { .. })).filter_map(as_file).collect();
    if shortcuts.len() == things.len() {
        let mut list = (shortcuts.len() as u32).to_le_bytes().to_vec();
        for (i, (name, bytes)) in shortcuts.iter().enumerate() {
            list.extend_from_slice(&file(name, bytes.len() as u32)[4..]);
            set(&data, named(w!("FileContents")), i as i32, bytes)?;
        }
        set(&data, promised(), -1, &list)?;
    }
    Ok(data)
}

/// These files as Explorer itself would offer them, wherever each one is.
pub fn object(paths: &[PathBuf]) -> Result<IDataObject> {
    unsafe {
        let lists: Vec<*const ITEMIDLIST> = paths
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_path())).cast_const())
            .filter(|l| !l.is_null())
            .collect();
        if lists.is_empty() {
            return Err(Error::from(ERROR_FILE_NOT_FOUND));
        }
        let made = SHCreateShellItemArrayFromIDLists(&lists).and_then(|all| all.BindToHandler(None, &BHID_DataObject));
        lists.iter().for_each(|l| ILFree(Some(*l)));
        made
    }
}

/// Copies them, for Ctrl+V in another app.
pub fn copy(things: &[Thing]) -> Result<()> {
    let data = offer(things)?;
    for (format, value) in [(mine(), 1), (effect_format(), DROPEFFECT_COPY.0)] {
        let block = block(&u32::to_le_bytes(value));
        let medium = STGMEDIUM { tymed: MEMORY, u: STGMEDIUM_0 { hGlobal: block }, pUnkForRelease: Default::default() };
        unsafe { data.SetData(&kind(format, -1, MEMORY), &medium, true) }.inspect_err(|_| free(block))?;
    }
    unsafe {
        OleSetClipboard(&data)?;
        // It stays there after the island closes.
        OleFlushClipboard()
    }
}

/// Opens a file with the app that is for it, and a link in the browser.
pub fn open(what: &Thing) {
    match what {
        Thing::File(path) => _ = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(path.as_path()), None, None, SW_SHOWNORMAL) },
        Thing::Link { url, .. } => crate::launch::web(url),
        Thing::Text(_) => {}
    }
}

// The target.

thread_local! {
    /// Draws what is dragged beside the pointer, as Explorer does.
    static PICTURE: RefCell<Option<IDropTargetHelper>> = const { RefCell::new(None) };
    /// What is above the island now can be taken.
    static GOOD: Cell<bool> = const { Cell::new(false) };
}

/// Not agile, so that it is only ever called on the thread of the island,
/// where all else that it uses is.
#[implement(IDropTarget, Agile = false)]
struct Target {
    window: isize,
    probe: bool,
}

fn target(window: HWND, probe: bool) -> Result<IDropTarget> {
    if !probe {
        PICTURE.set(unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok());
    }
    Ok(Target { window: window.0 as isize, probe }.into())
}

/// Never a move, or the app it came from could delete the file.
fn answer(effect: *mut DROPEFFECT, good: bool) -> DROPEFFECT {
    let offered = unsafe { *effect };
    let mine = match good {
        false => DROPEFFECT_NONE,
        true if offered.contains(DROPEFFECT_COPY) => DROPEFFECT_COPY,
        true => offered & DROPEFFECT_LINK,
    };
    unsafe { *effect = mine };
    mine
}

/// Tells what draws the picture. Without it only the picture is missing.
fn paint(tell: impl FnOnce(&IDropTargetHelper) -> Result<()>) {
    PICTURE.with_borrow(|p| _ = p.as_ref().map(tell));
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let data = data.ok()?;
        let kind = kind_of(data);
        if self.probe {
            answer(effect, false);
            // A text is dragged too often within one app to open for it.
            learned(kind.is_some_and(|k| k != Kind::Text));
            return Ok(());
        }
        let good = kind.is_some() && !BUSY.get();
        GOOD.set(good);
        let effect = answer(effect, good);
        if good {
            // It may have come here before the probe was entered.
            learned(true);
            post(Event::Shelf(News::Above(true)));
        }
        let window = HWND(self.window as _);
        paint(|p| unsafe { p.DragEnter(window, data, &POINT { x: at.x, y: at.y }, effect) });
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let effect = answer(effect, !self.probe && GOOD.get());
        if !self.probe {
            paint(|p| unsafe { p.DragOver(&POINT { x: at.x, y: at.y }, effect) });
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if !self.probe {
            post(Event::Shelf(News::Above(false)));
            paint(|p| unsafe { p.DragLeave() });
        }
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let data = data.ok()?;
        let good = !self.probe && GOOD.get();
        let effect = answer(effect, good);
        if self.probe {
            return Ok(());
        }
        paint(|p| unsafe { p.Drop(data, &POINT { x: at.x, y: at.y }, effect) });
        if good {
            post(Event::Shelf(News::Dropped(take(data).unwrap_or_default())));
        }
        post(Event::Shelf(News::Above(false)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_lead_elsewhere() {
        for (name, good) in [
            ("a.png", "a.png"), ("..\\..\\evil.exe", "evil.exe"), ("../../evil", "evil"), ("C:\\x\\y.txt", "y.txt"),
            ("a:b?.txt", "a_b_.txt"), ("..", "File"), ("", "File"), (" .x. ", "x"),
        ] {
            assert_eq!(safe(name), good, "{name}");
        }
    }

    #[test]
    fn files_are_offered_as_explorer_does() {
        let _ = unsafe { OleInitialize(None) };
        let root = PathBuf::from(std::env::var_os("WINDIR").unwrap());
        // From two folders at once.
        let all = [root.join("win.ini"), root.join("System32\\drivers\\etc\\hosts")];
        let data = object(&all).unwrap();
        assert!(kind_of(&data) == Some(Kind::Files) && has(&data, named(w!("Shell IDList Array"))));
        // Windows may write its own folder in another case.
        let small = |all: &[PathBuf]| all.iter().map(|p| p.to_string_lossy().to_lowercase()).collect::<Vec<_>>();
        assert_eq!(small(&paths(&data).unwrap()), small(&all));
        assert!(object(&[root.join("not there at all")]).is_err());
    }
    #[test]
    fn a_link_goes_out_and_comes_back_the_same() {
        let _ = unsafe { OleInitialize(None) };
        let link = Thing::link("https://example.com/a?b=c", "A page: part 1/2").unwrap();
        let data = offer(&[link.clone()]).unwrap();
        assert_eq!((kind_of(&data), take(&data)), (Some(Kind::Link), Some(vec![link.clone()])));
        assert_eq!(text(&data, TEXT).unwrap(), "https://example.com/a?b=c");
        assert_eq!(names(&data), ["A page_ part 1-2.url"]);
        let inside = bytes(&data, named(w!("FileContents")), 0).unwrap();
        assert!(String::from_utf8_lossy(&inside).contains("URL=https://example.com/a?b=c\r\n"));
        // An address that is only text is a link too, and other text is not.
        let plain = offer(&[Thing::Text("https://example.com/x".into())]).unwrap();
        assert_eq!(take(&plain), Some(vec![Thing::link("https://example.com/x", "").unwrap()]));
        let words = offer(&[Thing::Text("two\r\nlines".into())]).unwrap();
        assert_eq!((kind_of(&words), take(&words)), (Some(Kind::Text), Some(vec![Thing::Text("two\r\nlines".into())])));
    }

    /// Offers files like a mail program does its attachments: only their
    /// names at first, and each as a stream or in memory once it is asked for.
    #[implement(IDataObject)]
    struct Mail(Vec<(&'static str, Vec<u8>, bool)>);

    impl IDataObject_Impl for Mail_Impl {
        fn GetData(&self, wanted: *const FORMATETC) -> Result<STGMEDIUM> {
            let wanted = unsafe { &*wanted };
            let memory = |bytes: &[u8]| STGMEDIUM { tymed: MEMORY, u: STGMEDIUM_0 { hGlobal: block(bytes) }, pUnkForRelease: Default::default() };
            if u32::from(wanted.cfFormat) == promised() {
                let mut list = (self.0.len() as u32).to_le_bytes().to_vec();
                self.0.iter().for_each(|f| list.extend_from_slice(&file(f.0, f.1.len() as u32)[4..]));
                return Ok(memory(&list));
            }
            let (_, bytes, streams) = self.0.get(wanted.lindex as usize).ok_or_else(|| Error::from(DV_E_LINDEX))?;
            if !streams {
                return Ok(memory(bytes));
            }
            let stream = unsafe { SHCreateMemStream(Some(bytes)) };
            Ok(STGMEDIUM { tymed: STREAM, u: STGMEDIUM_0 { pstm: std::mem::ManuallyDrop::new(stream) }, pUnkForRelease: Default::default() })
        }
        fn QueryGetData(&self, wanted: *const FORMATETC) -> windows::core::HRESULT {
            let format = u32::from(unsafe { &*wanted }.cfFormat);
            if [promised(), named(w!("FileContents"))].contains(&format) { S_OK } else { DV_E_FORMATETC }
        }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> windows::core::HRESULT {
            E_NOTIMPL
        }
        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: windows::core::BOOL) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn EnumFormatEtc(&self, _: u32) -> Result<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
            Err(E_NOTIMPL.into())
        }
        fn DUnadvise(&self, _: u32) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }

    #[test]
    fn attachments_of_a_mail_are_saved() {
        let _ = unsafe { OleInitialize(None) };
        let (first, second) = (b"first".to_vec(), vec![7u8; 200_000]);
        let mail: IDataObject = Mail(vec![("..\\Report.pdf", first.clone(), false), ("Report.pdf", second.clone(), true)]).into();
        assert_eq!(kind_of(&mail), Some(Kind::Promised));
        let saved: Vec<PathBuf> = take(&mail).unwrap().iter().map(|t| t.path().unwrap().into()).collect();
        // Two of one name stay two, and neither leaves the folder.
        assert_eq!(saved.len(), 2);
        assert!(saved.iter().all(|p| p.starts_with(received()) && p.parent() == saved[0].parent()));
        assert!(std::fs::read(&saved[0]).unwrap() == first && std::fs::read(&saved[1]).unwrap() == second);
        std::fs::remove_dir_all(saved[0].parent().unwrap()).unwrap();
    }

    #[test]
    fn several_things_go_out_together() {
        let _ = unsafe { OleInitialize(None) };
        let (a, b) = (Thing::link("https://a.com/", "Same").unwrap(), Thing::link("https://b.com/", "Same").unwrap());
        let data = offer(&[a.clone(), b]).unwrap();
        assert_eq!(text(&data, TEXT).unwrap(), "https://a.com/\r\nhttps://b.com/");
        assert_eq!(names(&data).len(), 2);
        let second = bytes(&data, named(w!("FileContents")), 1).unwrap();
        assert!(String::from_utf8_lossy(&second).contains("URL=https://b.com/"));
        // With a file among them, all are files.
        let root = PathBuf::from(std::env::var_os("WINDIR").unwrap());
        let data = offer(&[Thing::File(root.join("win.ini")), a, Thing::Text("words".into())]).unwrap();
        let all = paths(&data).unwrap();
        let ends: Vec<String> = all.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_lowercase()).collect();
        assert_eq!(ends, ["win.ini", "same.url", "words.txt"]);
        assert_eq!(std::fs::read_to_string(&all[2]).unwrap(), "words");
        std::fs::remove_dir_all(all[1].parent().unwrap()).unwrap();
    }

    /// Drops it on a folder the way Explorer does, and says what came of it.
    fn drop_on(folder: &Path, data: &IDataObject, allowed: DROPEFFECT, keys: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
        unsafe {
            let folder: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(folder), None).unwrap();
            let target: IDropTarget = folder.BindToHandler(None, &BHID_SFViewObject).unwrap();
            let mut effect = allowed;
            target.DragEnter(data, keys, POINTL::default(), &mut effect).unwrap();
            let shown = effect;
            effect = allowed;
            target.Drop(data, keys, POINTL::default(), &mut effect).unwrap();
            shown
        }
    }

    /// Lets Explorer finish what it does in the background.
    fn wait_for(path: &Path) -> bool {
        for _ in 0..200 {
            let mut m = MSG::default();
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            if path.exists() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    #[test]
    fn explorer_copies_what_is_dragged_out_and_never_moves_it() {
        use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON, MK_SHIFT};
        let _ = unsafe { OleInitialize(None) };
        let root = std::env::temp_dir().join(format!("skylight-copy-{}", std::process::id()));
        let from = root.join("from");
        std::fs::create_dir_all(from.join("folder")).unwrap();
        let (file, inside) = (from.join("a.txt"), from.join("folder").join("b.txt"));
        std::fs::write(&file, "a").unwrap();
        std::fs::write(&inside, "b").unwrap();
        let all = [file.clone(), from.join("folder")];
        // On the same drive Explorer would move it, and with Shift anywhere.
        for (i, keys) in [MK_LBUTTON, MK_LBUTTON | MK_SHIFT, MK_LBUTTON | MK_CONTROL].into_iter().enumerate() {
            let to = root.join(format!("to{i}"));
            std::fs::create_dir_all(&to).unwrap();
            let shown = drop_on(&to, &object(&all).unwrap(), DROPEFFECT(crate::drag::COPY), keys);
            assert!(!shown.contains(DROPEFFECT_MOVE), "{keys:?}");
            // With Shift it is refused, and else copied.
            if shown != DROPEFFECT_NONE {
                assert!(wait_for(&to.join("a.txt")) && wait_for(&to.join("folder").join("b.txt")), "{keys:?}");
            }
            std::thread::sleep(Duration::from_millis(150));
            assert!(file.exists() && inside.exists(), "{keys:?}");
        }
        assert!(root.join("to0").join("folder").join("b.txt").exists());
        // This is what it would do if the island allowed a move.
        let to = root.join("moved");
        std::fs::create_dir_all(&to).unwrap();
        let any = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        assert_eq!(drop_on(&to, &object(&all).unwrap(), any, MK_LBUTTON), DROPEFFECT_MOVE);
        assert!(wait_for(&to.join("a.txt")));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_recycle_bin_takes_nothing_from_the_shelf() {
        let _ = unsafe { OleInitialize(None) };
        let file = std::env::temp_dir().join(format!("skylight-bin-{}.txt", std::process::id()));
        std::fs::write(&file, "a").unwrap();
        unsafe {
            let bin: IShellItem = SHCreateItemFromParsingName(w!("::{645FF040-5081-101B-9F08-00AA002F954E}"), None).unwrap();
            let target: IDropTarget = bin.BindToHandler(None, &BHID_SFViewObject).unwrap();
            let mut effect = DROPEFFECT(crate::drag::COPY);
            // Only asked, never dropped.
            let _ = target.DragEnter(&object(&[file.clone()]).unwrap(), MODIFIERKEYS_FLAGS(1), POINTL::default(), &mut effect);
            assert_eq!(effect, DROPEFFECT_NONE);
            let _ = target.DragLeave();
        }
        std::fs::remove_file(file).unwrap();
    }
}
