//! Notices files that are dragged or copied anywhere, and takes those that are
//! dropped on the island.

use crate::sources::clips::os::{block, free, named, read};
use crate::sources::shelf::News;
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
/// The clipboard's number for a list of files.
const FILES: u32 = 15;

#[link(name = "user32")]
unsafe extern "system" {
    fn AddClipboardFormatListener(window: *mut c_void) -> i32;
    fn RemoveClipboardFormatListener(window: *mut c_void) -> i32;
}

/// Something is being dragged.
#[derive(Clone, Copy)]
struct Haul {
    since: Instant,
    /// Whether it is files, once that is known.
    files: Option<bool>,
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
        HAUL.set(Some(Haul { since: Instant::now(), files: None }));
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
    if haul.files == Some(true) {
        post(Event::Shelf(News::Over));
    }
}

/// It is known now what is dragged.
fn learned(files: bool) {
    hide();
    let Some(haul) = HAUL.get().filter(|h| h.files.is_none()) else { return };
    HAUL.set(Some(Haul { files: Some(files), ..haul }));
    if files {
        post(Event::Shelf(News::Near));
    }
}

fn tick(probe: HWND) {
    let down = [VK_LBUTTON, VK_RBUTTON].into_iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
    let Some(haul) = HAUL.get().filter(|_| down) else { return over() };
    match haul.files {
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
                post(Event::Shelf(News::Copied(paths, cut)));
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
    unsafe { data.QueryGetData(&kind(format, -1, MEMORY)) }.is_ok()
}

/// Files that are not on the disk yet, such as a picture from a browser.
fn promised() -> u32 {
    named(w!("FileGroupDescriptorW"))
}

fn has_files(data: &IDataObject) -> bool {
    has(data, FILES) || has(data, promised())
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

fn receive(data: &IDataObject) -> Option<Vec<PathBuf>> {
    /// Size of one entry in the list, and what of it says that it is a folder.
    const EACH: usize = 592;
    const FOLDER: u32 = 0x10;
    let list = bytes(data, promised(), -1)?;
    let long = |at: usize| Some(u32::from_le_bytes(list.get(at..at + 4)?.try_into().ok()?));
    // A folder for each time, so the names can stay as they are.
    let folder = received().join(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis().to_string());
    std::fs::create_dir_all(&folder).ok()?;
    let mut saved = vec![];
    for i in 0..(long(0)? as usize).min((list.len() - 4) / EACH) {
        let at = 4 + i * EACH;
        let (flags, about) = (long(at)?, long(at + 36)?);
        if flags & FD_ATTRIBUTES.0 as u32 != 0 && about & FOLDER != 0 {
            continue;
        }
        let units = list[at + 72..at + EACH].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0);
        let name = safe(&String::from_utf16_lossy(&units.collect::<Vec<_>>()));
        let Some(mut all) = bytes(data, named(w!("FileContents")), i as i32) else { continue };
        // Memory comes in blocks, so its end may not be part of the file.
        if flags & FD_FILESIZE.0 as u32 != 0 && long(at + 64)? == 0 {
            all.truncate(long(at + 68)? as usize);
        }
        let mut path = folder.join(&name);
        let mut turn = 2;
        while path.exists() {
            path = folder.join(format!("{turn} {name}"));
            turn += 1;
        }
        if std::fs::File::create_new(&path).and_then(|mut f| f.write_all(&all)).is_ok() {
            saved.push(path);
        }
    }
    (!saved.is_empty()).then_some(saved)
}

// Handing files out.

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
pub fn copy(paths: &[PathBuf]) -> Result<()> {
    let data = object(paths)?;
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

/// Opens a file with the app that is for it.
pub fn open(path: &Path) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(path), None, None, SW_SHOWNORMAL) };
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
        let files = has_files(data);
        if self.probe {
            answer(effect, false);
            learned(files);
            return Ok(());
        }
        let good = files && !BUSY.get();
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
            let found = paths(data).or_else(|| receive(data)).unwrap_or_default();
            post(Event::Shelf(News::Dropped(found)));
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
        assert!(has_files(&data) && has(&data, named(w!("Shell IDList Array"))));
        // Windows may write its own folder in another case.
        let small = |all: &[PathBuf]| all.iter().map(|p| p.to_string_lossy().to_lowercase()).collect::<Vec<_>>();
        assert_eq!(small(&paths(&data).unwrap()), small(&all));
        assert!(object(&[root.join("not there at all")]).is_err());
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
