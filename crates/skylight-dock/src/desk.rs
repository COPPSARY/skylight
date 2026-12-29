//! The windows that are open, and which app each belongs to.

use std::collections::HashMap;
use windows::core::{BOOL, GUID, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

/// What a window says about its app. Most say only some of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Owner {
    /// The id that Windows groups by, or the program.
    pub id: String,
    pub exe: String,
    /// How to start it again, its icon and its name, where the app has its own
    /// idea of that. A browser has one icon for each profile.
    pub run: String,
    pub icon: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Window {
    pub at: HWND,
    pub owner: Owner,
    pub title: String,
}

#[derive(Default)]
pub struct Desk {
    /// Asking a program who it is takes a while, and the answer stays.
    known: HashMap<isize, Owner>,
    /// In front first.
    pub all: Vec<Window>,
}

impl Desk {
    /// Looks again. True if windows came, went or changed their title.
    pub fn look(&mut self) -> bool {
        let mut found: Vec<HWND> = vec![];
        let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut found as *mut _ as isize)) };
        self.known.retain(|w, _| found.iter().any(|f| f.0 as isize == *w));
        let all: Vec<Window> = found.into_iter().filter(|w| crate::stage::takes(*w)).map(|at| {
            let owner = self.known.entry(at.0 as isize).or_insert_with(|| owner(at)).clone();
            Window { at, owner, title: title(at) }
        }).collect();
        let same = all.len() == self.all.len()
            && all.iter().all(|w| self.all.iter().any(|o| o.at == w.at && o.title == w.title));
        self.all = all;
        !same
    }

    fn open(&self) -> impl Iterator<Item = HWND> + '_ {
        let there = |w: &HWND| !unsafe { IsIconic(*w) }.as_bool();
        // A test only wants its own windows to count.
        #[cfg(debug_assertions)]
        let there = move |w: &HWND| {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(*w, Some(&mut pid)) };
            there(w) && std::env::var("DOCK_SEES").ok().and_then(|v| v.parse().ok()).is_none_or(|only: u32| only == pid)
        };
        self.all.iter().map(|w| w.at).filter(there)
    }

    /// Whether a window fills the screen, in front or not.
    pub fn filled(&self) -> bool {
        self.open().any(|w| filling(w) && crate::stage::holds(w))
    }

    /// Whether a window is in one of these places.
    pub fn covers(&self, places: &[RECT]) -> bool {
        self.open().any(|w| {
            // Without the edges that nobody sees, for resizing.
            let mut r = RECT::default();
            let known = unsafe { DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
            known.is_ok() && places.iter().any(|p| crate::stage::meets(&crate::stage::local(r), p))
        })
    }

    /// An app may only say who it is after its window is there.
    pub fn forget(&mut self, window: HWND) {
        self.known.remove(&(window.0 as isize));
    }
}

pub fn filling(window: HWND) -> bool {
    unsafe { IsZoomed(window) }.as_bool()
}

unsafe extern "system" fn add(window: HWND, to: LPARAM) -> BOOL {
    if belongs(window) {
        unsafe { (*(to.0 as *mut Vec<HWND>)).push(window) };
    }
    BOOL(1)
}

/// Whether the taskbar would show it.
pub fn belongs(window: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return false;
        }
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        let aside = style.contains(WS_EX_TOOLWINDOW) || style.contains(WS_EX_NOACTIVATE) || owned;
        if aside && !style.contains(WS_EX_APPWINDOW) || GetWindowTextLengthW(window) == 0 {
            return false;
        }
        // On another desktop, or an app that sleeps.
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        cloaked == 0
    }
}

pub fn title(window: HWND) -> String {
    let mut text = [0u16; 256];
    let len = unsafe { GetWindowTextW(window, &mut text) } as usize;
    String::from_utf16_lossy(&text[..len])
}

/// What the taskbar calls the windows of folders.
pub const EXPLORER: &str = "Microsoft.Windows.Explorer";
const APP: GUID = GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3);

/// The file of a program that runs.
fn file(process: HANDLE) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut len = text.len() as u32;
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&text[..len as usize]))
}

pub fn exe(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let file = file(process);
        let _ = CloseHandle(process);
        file
    }
}

fn owner(window: HWND) -> Owner {
    let mut me = Owner::default();
    unsafe {
        if let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(window) {
            let get = |pid| -> String {
                let key = PROPERTYKEY { fmtid: APP, pid };
                let Ok(mut value) = store.GetValue(&key) else { return String::new() };
                let text = PropVariantToStringAlloc(&value);
                let _ = PropVariantClear(&mut value);
                let Ok(text) = text else { return String::new() };
                let read = text.to_string().unwrap_or_default();
                CoTaskMemFree(Some(text.0.cast()));
                read
            };
            (me.id, me.run, me.icon, me.name) = (get(5), get(2), get(3), get(4));
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            me.exe = file(process).unwrap_or_default();
            let mut text = [0u16; 1024];
            let mut len = text.len() as u32;
            if me.id.is_empty() && GetApplicationUserModelId(process, &mut len, Some(PWSTR(text.as_mut_ptr()))) == ERROR_SUCCESS {
                me.id = String::from_utf16_lossy(&text[..(len as usize).saturating_sub(1)]);
            }
            let _ = CloseHandle(process);
        }
    }
    if me.id.is_empty() {
        me.id = me.exe.clone();
    }
    if me.id.to_ascii_lowercase().ends_with("\\explorer.exe") {
        me.id = EXPLORER.into();
    }
    // The name may be a reference into a file, which is of no use here.
    if me.name.starts_with('@') {
        me.name.clear();
    }
    me
}

/// The window in front, or the one that owns it.
pub fn front() -> HWND {
    unsafe {
        let window = GetForegroundWindow();
        let top = GetAncestor(window, GA_ROOTOWNER);
        if top.is_invalid() { window } else { top }
    }
}

/// Brings a window to the front. The user just clicked, but on a window that
/// takes no focus, so Windows wants to see some input first.
pub fn show(window: HWND) {
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        if !SetForegroundWindow(window).as_bool() || GetForegroundWindow() != window {
            let nothing = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
            SendInput(&[nothing], size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(window);
        }
        let _ = SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS);
    }
}

pub fn lower(window: HWND) {
    let _ = unsafe { ShowWindowAsync(window, SW_MINIMIZE) };
}

pub fn close(window: HWND) {
    let _ = unsafe { PostMessageW(Some(window), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) };
}

pub fn end(window: HWND) {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(process, 1);
            let _ = CloseHandle(process);
        }
    }
}

/// Presses keys together, such as the one of Windows and A.
pub fn press(keys: &[VIRTUAL_KEY]) {
    let one = |key: &VIRTUAL_KEY, up| {
        let mut i = INPUT { r#type: INPUT_KEYBOARD, ..Default::default() };
        i.Anonymous.ki = KEYBDINPUT { wVk: *key, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: crate::keys::OWN, ..Default::default() };
        i
    };
    let all: Vec<INPUT> = keys.iter().map(|k| one(k, false)).chain(keys.iter().rev().map(|k| one(k, true))).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

/// Two names of the same app. Case never matters in them.
pub fn alike(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// Whether two paths are the same program. One that updates itself often starts
/// a copy in a folder below its own, which has another name every time.
pub fn same_program(a: &str, b: &str) -> bool {
    if alike(a, b) {
        return true;
    }
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (Some((da, fa)), Some((db, fb))) = (a.rsplit_once('\\'), b.rsplit_once('\\')) else { return false };
    let below = |d: &str, up: &str| up.matches('\\').count() > 2 && d.strip_prefix(up).is_some_and(|r| r.starts_with('\\'));
    fa == fb && (below(da, db) || below(db, da))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_updates_itself_stays_the_same() {
        let (stub, real) = ("C:\\Users\\a\\AppData\\Local\\Chat\\Chat.exe", "c:\\users\\A\\AppData\\Local\\Chat\\app-1.2\\chat.exe");
        assert!(same_program(stub, real) && same_program(real, stub) && same_program(stub, stub));
        assert!(!same_program("C:\\Tools\\a.exe", "C:\\Tools\\x\\a.exe"), "too close to the top to tell");
        assert!(!same_program("C:\\a\\b\\c\\setup.exe", "C:\\a\\b\\cd\\setup.exe"));
        assert!(!same_program("", "") && !same_program("a.exe", "b.exe"));
    }

    #[test]
    fn this_desktop_can_be_read() {
        let mut desk = Desk::default();
        desk.look();
        for w in &desk.all {
            println!("{:?} {:?}", w.title, w.owner);
            assert!(!w.title.is_empty() && !w.owner.id.is_empty());
        }
        assert!(!desk.look(), "nothing changed meanwhile");
    }
}
