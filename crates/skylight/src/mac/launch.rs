//! Brings the app behind an activity to the front.

use crate::sources::apps::{belongs, exe, stem};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::NSString;

type Object = Retained<AnyObject>;

/// Apps that are running, with their process numbers.
/// Parts of the system where something can be done about what is shown.
pub enum Place {
    Power,
    Bluetooth,
    Tasks,
}

pub fn settings(place: Place) {
    std::thread::spawn(move || {
        let args: &[&str] = match place {
            Place::Power => &["x-apple.systempreferences:com.apple.Battery-Settings.extension"],
            Place::Bluetooth => &["x-apple.systempreferences:com.apple.BluetoothSettings"],
            Place::Tasks => &["-a", "Activity Monitor"],
        };
        let _ = std::process::Command::new("/usr/bin/open").args(args).status();
    });
}

/// Opens the app in this folder, or brings it up if it runs.
pub fn start(id: &str) {
    let id = id.to_string();
    std::thread::spawn(move || std::process::Command::new("/usr/bin/open").arg("-a").arg(id).status());
}

/// Opens an address in the browser.
pub fn web(address: &str) {
    let address = address.to_string();
    std::thread::spawn(move || std::process::Command::new("/usr/bin/open").arg(address).status());
}

fn running() -> Vec<(u32, Object)> {
    unsafe {
        let workspace: Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let all: Object = msg_send![&*workspace, runningApplications];
        let count: usize = msg_send![&*all, count];
        (0..count)
            .map(|i| {
                let app: Object = msg_send![&*all, objectAtIndex: i];
                let pid: i32 = msg_send![&*app, processIdentifier];
                (pid as u32, app)
            })
            .collect()
    }
}

fn front(app: &AnyObject) {
    unsafe {
        let _: Bool = msg_send![app, unhide];
        // All its windows, even while another app is in front.
        let _: Bool = msg_send![app, activateWithOptions: 3usize];
    }
}

/// `id` is a bundle identifier, or the name of a program.
pub fn focus(id: &str) {
    let found = running().into_iter().find(|(pid, app)| {
        let bundle: Option<Retained<NSString>> = unsafe { msg_send![&**app, bundleIdentifier] };
        bundle.is_some_and(|b| b.to_string().eq_ignore_ascii_case(id))
            || exe(*pid).is_some_and(|path| belongs(id, &stem(&path)))
    });
    match found {
        Some((_, app)) => front(&app),
        None if id.contains('.') => {
            let _ = std::process::Command::new("/usr/bin/open").arg("-b").arg(id).status();
        }
        None => {}
    }
}

/// Brings up the first app among `pids`, in order. A tool in a terminal is
/// found through the terminal, which is one of its parents.
pub fn focus_process(pids: &[u32]) {
    let apps = running();
    let found = pids.iter().find_map(|pid| {
        apps.iter().find(|(p, app)| {
            // Helpers without windows cannot be brought anywhere.
            let policy: isize = unsafe { msg_send![&**app, activationPolicy] };
            p == pid && policy == 0
        })
    });
    if let Some((_, app)) = found {
        front(app);
    }
}

/// True when the app in front is one of `pids`.
pub fn in_front(pids: &[u32]) -> bool {
    running().iter().any(|(pid, app)| {
        let active: Bool = unsafe { msg_send![&**app, isActive] };
        active.as_bool() && pids.contains(pid)
    })
}
