//! Brings the app behind an activity to the front.

use crate::sources::apps::{belongs, exe, stem};
use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Parts of the system where something can be done about what is shown.
pub enum Place {
    Power,
    Bluetooth,
    Tasks,
    Notifications,
}

pub fn settings(place: Place) {
    std::thread::spawn(move || unsafe {
        let page = match place {
            Place::Power => w!("ms-settings:powersleep"),
            Place::Bluetooth => w!("ms-settings:bluetooth"),
            Place::Tasks => w!("taskmgr.exe"),
            Place::Notifications => w!("ms-settings:notifications"),
        };
        ShellExecuteW(None, w!("open"), page, None, None, SW_SHOWNORMAL);
    });
}

/// Opens an address in the browser.
pub fn web(address: &str) {
    let address = HSTRING::from(address);
    std::thread::spawn(move || unsafe {
        ShellExecuteW(None, w!("open"), &address, None, None, SW_SHOWNORMAL);
    });
}

/// `id` is an app id, or an executable name for classic programs.
pub fn focus(id: &str) {
    let mut find = Find { id, found: None };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut find as *mut _ as isize));
        if let Some(window) = find.found {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        } else if activate(id).is_err() {
            start(id);
        }
    }
}

/// Brings up the first visible window owned by one of `pids`, in order.
pub fn focus_process(pids: &[u32]) {
    let mut find = Owned { pids, best: None };
    unsafe {
        let _ = EnumWindows(Some(visit_owned), LPARAM(&mut find as *mut _ as isize));
        if let Some((_, window)) = find.best {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        }
    }
}

/// True when the window in front belongs to one of `pids`.
pub fn in_front(pids: &[u32]) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pids.contains(&pid)
}

struct Owned<'a> {
    pids: &'a [u32],
    best: Option<(usize, HWND)>,
}

unsafe extern "system" fn visit_owned(window: HWND, l: LPARAM) -> BOOL {
    unsafe {
        let find = &mut *(l.0 as *mut Owned);
        if IsWindowVisible(window).as_bool() && GetWindowTextLengthW(window) > 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            if let Some(rank) = find.pids.iter().position(|p| *p == pid) {
                if find.best.is_none_or(|b| rank < b.0) {
                    find.best = Some((rank, window));
                }
            }
        }
    }
    true.into()
}

unsafe fn activate(id: &str) -> Result<()> {
    unsafe {
        let shell: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        shell.ActivateApplication(&HSTRING::from(id), None, AO_NONE)?;
    }
    Ok(())
}

/// Opens an app by its id in the Start menu, as that does. Also brings up a
/// classic program that has only hidden windows. Says nothing if there is none.
pub fn start(id: &str) {
    let item = HSTRING::from(format!("shell:AppsFolder\\{id}"));
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut ask = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
            lpFile: PCWSTR(item.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = ShellExecuteExW(&mut ask);
        CoUninitialize();
    });
}

struct Find<'a> {
    id: &'a str,
    found: Option<HWND>,
}

unsafe extern "system" fn visit(window: HWND, l: LPARAM) -> BOOL {
    unsafe {
        let find = &mut *(l.0 as *mut Find);
        if !IsWindowVisible(window).as_bool() || GetWindowTextLengthW(window) == 0 {
            return true.into();
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if exe(pid).is_some_and(|path| belongs(find.id, &stem(&path))) {
            find.found = Some(window);
            return false.into();
        }
    }
    true.into()
}
