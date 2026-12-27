//! Brings the app behind an activity to the front. The desktop does it for any
//! window where it can be asked to. Elsewhere only windows of X programs can be
//! seen and raised from here; players and installed apps are asked to show
//! themselves.

use crate::desk;
use crate::sources::apps::{entries, entry, exe, stem};
use crate::sources::{calls, media};
use crate::window::{meets, Atoms, RECT};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;

struct X {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

fn x() -> Option<&'static X> {
    static X_: OnceLock<Option<X>> = OnceLock::new();
    X_.get_or_init(|| {
        let (conn, number) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots[number].root;
        let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
        Some(X { conn, root, atoms })
    })
    .as_ref()
}

fn numbers(x: &X, window: Window, what: Atom, kind: AtomEnum) -> Vec<u32> {
    let read = x.conn.get_property(false, window, what, kind, 0, 4096).ok().and_then(|c| c.reply().ok());
    read.and_then(|r| Some(r.value32()?.collect())).unwrap_or_default()
}

/// A window of an app, with everything that says whether it is in the way.
fn over(x: &X, window: Window, area: &RECT, desk: Option<u32>) -> Option<bool> {
    let states = numbers(x, window, x.atoms._NET_WM_STATE, AtomEnum::ATOM);
    let kinds = numbers(x, window, x.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM);
    let aside = states.iter().any(|s| [x.atoms._NET_WM_STATE_HIDDEN, x.atoms._NET_WM_STATE_SKIP_TASKBAR].contains(s))
        || kinds.iter().any(|k| [x.atoms._NET_WM_WINDOW_TYPE_DESKTOP, x.atoms._NET_WM_WINDOW_TYPE_DOCK].contains(k));
    let place = numbers(x, window, x.atoms._NET_WM_DESKTOP, AtomEnum::CARDINAL).first().copied();
    // The highest number means every workspace.
    let elsewhere = place.is_some_and(|p| p != u32::MAX && desk.is_some_and(|d| d != p));
    if aside || elsewhere || owner(x, window) == Some(std::process::id()) {
        return None;
    }
    let size = x.conn.get_geometry(window).ok()?;
    let at = x.conn.translate_coordinates(window, x.root, 0, 0).ok()?;
    let (size, at) = (size.reply().ok()?, at.reply().ok()?);
    let sides = |what| <[u32; 4]>::try_from(numbers(x, window, what, AtomEnum::CARDINAL)).unwrap_or_default().map(|v| v as i32);
    // Some windows include their shadow, others leave out their title bar.
    let (shadow, frame) = (sides(x.atoms._GTK_FRAME_EXTENTS), sides(x.atoms._NET_FRAME_EXTENTS));
    let (left, top) = (i32::from(at.dst_x), i32::from(at.dst_y));
    let whole = RECT {
        left: left + shadow[0] - frame[0],
        top: top + shadow[2] - frame[2],
        right: left + i32::from(size.width) - shadow[1] + frame[1],
        bottom: top + i32::from(size.height) - shadow[3] + frame[3],
    };
    Some(meets(&whole, area))
}

/// Width of all the displays together, in pixels.
pub fn width() -> Option<i32> {
    let x = x()?;
    Some(x.conn.get_geometry(x.root).ok()?.reply().ok()?.width.into())
}

/// True while the window of an app covers part of `area`, whichever is in
/// front.
pub fn covered(area: &RECT) -> bool {
    if let Some(told) = desk::covered(area) {
        return told;
    }
    let Some(x) = x() else { return false };
    let desk = numbers(x, x.root, x.atoms._NET_CURRENT_DESKTOP, AtomEnum::CARDINAL).first().copied();
    managed(x).into_iter().any(|w| over(x, w, area, desk) == Some(true))
}

/// The window in front, if it is one of an X program.
pub fn front() -> Option<Window> {
    let x = x()?;
    numbers(x, x.root, x.atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW).first().copied().filter(|w| *w != 0)
}

fn owner(x: &X, window: Window) -> Option<u32> {
    numbers(x, window, x.atoms._NET_WM_PID, AtomEnum::CARDINAL).first().copied()
}

/// All top windows the desktop manages.
fn managed(x: &X) -> Vec<Window> {
    numbers(x, x.root, x.atoms._NET_CLIENT_LIST, AtomEnum::WINDOW)
}

fn raise(x: &X, window: Window) {
    // 2: asked for by the user through a tool such as a taskbar.
    let event = ClientMessageEvent::new(32, window, x.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    let _ = x.conn.send_event(false, x.root, mask, event);
    let _ = x.conn.flush();
}

/// Brings up a window of this program.
pub fn show(window: Window) {
    if let Some(x) = x() {
        raise(x, window);
    }
}

/// Parts of the system where something can be done about what is shown.
#[derive(Clone, Copy)]
pub enum Place {
    Power,
    Bluetooth,
    Tasks,
}

pub fn settings(place: Place) {
    std::thread::spawn(move || {
        let start = |program: &str, page: Option<&str>| {
            let child = Command::new(program).args(page).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            child.and_then(|mut c| c.wait()).is_ok()
        };
        if crate::kde::session() {
            // The names of the pages in Plasma 6, then in Plasma 5.
            let pages: &[&str] = match place {
                Place::Power => &["kcm_powerdevilprofilesconfig", "powerdevilprofilesconfig"],
                Place::Bluetooth => &["kcm_bluetooth"],
                Place::Tasks => {
                    let _ = start("plasma-systemmonitor", None) || start("ksysguard", None);
                    return;
                }
            };
            let known = Command::new("kcmshell6").arg("--list").output()
                .or_else(|_| Command::new("kcmshell5").arg("--list").output());
            let known = known.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            let found = pages.iter().find(|p| known.split_whitespace().any(|k| k == **p));
            start("systemsettings", Some(found.unwrap_or(&pages[0])));
            return;
        }
        let _ = match place {
            Place::Power => start("gnome-control-center", Some("power")),
            Place::Bluetooth => start("gnome-control-center", Some("bluetooth")),
            Place::Tasks => start("gnome-system-monitor", None) || start("plasma-systemmonitor", None),
        };
    });
}

/// Opens an address in the browser.
pub fn web(address: &str) {
    let address = address.to_string();
    std::thread::spawn(move || {
        let child = Command::new("xdg-open").arg(address).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        child.and_then(|mut c| c.wait())
    });
}

/// `id` is a player, an installed app or a program file.
pub fn focus(id: &str) {
    let id = id.to_string();
    // Asking other programs can take a while.
    std::thread::spawn(move || {
        let path = id.starts_with('/').then_some(id.as_str());
        let name = path.map_or_else(|| id.clone(), stem);
        // A player may only be able to say that it is ready, not come forward.
        let pids = media::pid(&id).map_or_else(|| {
            calls::running().into_iter().filter(|r| stem(&r.1) == name.to_lowercase()).map(|r| r.0).collect()
        }, |pid| vec![pid]);
        if desk::raise(&pids) || media::raise(&id) {
            return;
        }
        if let Some(x) = x() {
            let found = managed(x).into_iter().find(|w| {
                owner(x, *w).and_then(exe).is_some_and(|e| stem(&e) == name.to_lowercase())
            });
            if let Some(window) = found {
                return raise(x, window);
            }
        }
        // Starting an app that runs already brings it up.
        if let Some(app) = entry(entries(), &name, path) {
            run(&app.id);
        }
    });
}

/// Starts the app with this desktop entry.
pub fn start(id: &str) {
    let id = id.to_string();
    std::thread::spawn(move || run(&id));
}

fn run(id: &str) {
    let start = |program: &str, how: &[&str]| {
        Command::new(program).args(how).arg(id).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    };
    // Plasma can be without GTK.
    if let Ok(mut child) = start("gtk-launch", &[]).or_else(|_| start("kstart", &["--application"])) {
        let _ = child.wait();
    }
}

/// Brings up the first window owned by one of `pids`, in order.
pub fn focus_process(pids: &[u32]) {
    if desk::raise(pids) {
        return;
    }
    let Some(x) = x() else { return };
    let windows = managed(x);
    let found = pids.iter().find_map(|p| windows.iter().find(|w| owner(x, **w) == Some(*p)));
    if let Some(window) = found {
        raise(x, *window);
    }
}

/// True when the window in front belongs to one of `pids`.
pub fn in_front(pids: &[u32]) -> bool {
    if let Some(told) = desk::in_front(pids) {
        return told;
    }
    x().and_then(|x| owner(x, front()?)).is_some_and(|p| pids.contains(&p))
}
