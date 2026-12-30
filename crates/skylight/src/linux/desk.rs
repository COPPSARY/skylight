//! What the desktop tells about windows and the screen, which Wayland lets no
//! program see itself. GNOME tells through the extension that is installed with
//! the island, KDE Plasma through a script the island loads into KWin. Without
//! either, only the windows of X programs are known.

use crate::hyprland;
use crate::kde;
use crate::sources::{bus, post, Desktop, Event};
use crate::window::{meets, RECT};
use std::sync::{Mutex, OnceLock};
use zbus::blocking::{Connection, MessageIterator};
use zbus::MatchRule;

const NAME: &str = "io.github.coppsary.Skylight.Desktop";
const PATH: &str = "/io/github/coppsary/Skylight/Desktop";

/// A window: its process, x, y, width, height, whether it fills the screen,
/// and whether it has the keyboard.
type Told = (u32, i32, i32, i32, i32, bool, bool);

struct Seen {
    pid: u32,
    area: RECT,
    full: bool,
    front: bool,
}

/// Windows that can be seen now, the one in front last. None without the
/// extension.
static WINDOWS: Mutex<Option<Vec<Seen>>> = Mutex::new(None);

fn bus() -> Option<&'static Connection> {
    static BUS: OnceLock<Option<Connection>> = OnceLock::new();
    BUS.get_or_init(bus::session).as_ref()
}

fn ask<A, R>(what: &str, with: &A) -> Option<R>
where
    A: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
    R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
{
    bus()?.call_method(Some(NAME), PATH, Some(NAME), what, with).ok()?.body().deserialize().ok()
}

impl From<Told> for Seen {
    fn from((pid, x, y, w, h, full, front): Told) -> Self {
        Self { pid, area: RECT { left: x, top: y, right: x + w, bottom: y + h }, full, front }
    }
}

fn keep(told: Option<Vec<Told>>) {
    *WINDOWS.lock().unwrap() = told.map(|all| all.into_iter().map(Seen::from).collect());
    post(Event::Desktop(Desktop::Windows));
}

/// Plasma on Wayland. On X11 the windows can be asked for directly.
fn kwin() -> bool {
    kde::session() && std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v == "wayland")
}

/// Follows the windows from now on.
pub fn start() {
    crate::caelestia::watch();
    if hyprland::session() {
        return hyprland::watch(keep);
    }
    if kwin() {
        return kde::watch(keep);
    }
    let rules = [
        MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .and_then(|b| b.member("NameOwnerChanged"))
            .and_then(|b| b.add_arg(NAME)),
        MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .path(PATH)
            .and_then(|b| b.interface(NAME))
            .and_then(|b| b.member("Changed")),
    ];
    for (i, rule) in rules.into_iter().flatten().enumerate() {
        std::thread::spawn(move || {
            let bus = bus::session()?;
            let news = MessageIterator::for_match_rule(rule.build(), &bus, Some(16)).ok()?;
            if i == 0 {
                keep(ask("Windows", &()));
            }
            for message in news.flatten() {
                // The extension came or went, as it does when the screen locks.
                keep(if i == 0 { ask("Windows", &()) } else { message.body().deserialize::<(Vec<Told>,)>().ok().map(|t| t.0) });
            }
            Some(())
        });
    }
}

/// Whether the desktop tells about all windows.
pub fn sees() -> bool {
    WINDOWS.lock().unwrap().is_some()
}

/// The desktop could tell, but its extension does not run.
pub fn missing() -> bool {
    let set = |name: &str, what: &str| std::env::var(name).is_ok_and(|v| v.contains(what));
    !sees() && set("XDG_CURRENT_DESKTOP", "GNOME") && set("XDG_SESSION_TYPE", "wayland")
}

/// True while the window of another program covers part of `area`.
pub fn covered(area: &RECT) -> Option<bool> {
    let all = WINDOWS.lock().unwrap();
    let mine = std::process::id();
    all.as_ref().map(|all| all.iter().any(|w| w.pid != mine && meets(&w.area, area)))
}

/// True while what is in front at `area` fills the screen.
pub fn full(area: &RECT) -> Option<bool> {
    let all = WINDOWS.lock().unwrap();
    all.as_ref().map(|all| all.iter().rev().find(|w| meets(&w.area, area)).is_some_and(|w| w.full))
}

/// True when the window with the keyboard belongs to one of `pids`.
pub fn in_front(pids: &[u32]) -> Option<bool> {
    let all = WINDOWS.lock().unwrap();
    all.as_ref().map(|all| all.iter().any(|w| w.front && pids.contains(&w.pid)))
}

/// Brings up a window of the first of `pids` that has one. False if none has.
pub fn raise(pids: &[u32]) -> bool {
    if pids.is_empty() || !sees() {
        return false;
    }
    if hyprland::session() {
        hyprland::raise(pids)
    } else if kwin() {
        kde::raise(pids)
    } else {
        ask("Raise", &(pids,)) == Some(true)
    }
}

/// Stops following, as the island leaves.
pub fn stop() {
    if hyprland::session() {
        hyprland::unwatch();
    } else if kwin() {
        kde::unwatch();
    }
}

/// A small PNG of part of the screen, without the island.
pub fn look(area: &RECT) -> Option<Vec<u8>> {
    let size = (area.right - area.left, area.bottom - area.top);
    // KWin and Hyprland give no picture that leaves the island out, so glass stays clear.
    if sees() && !kwin() && !hyprland::session() { ask("Look", &(area.left, area.top, size.0, size.1)) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_in_the_way_are_known() {
        let island = RECT { left: 800, top: 8, right: 1100, bottom: 45 };
        let set = |all: &[Told]| *WINDOWS.lock().unwrap() = Some(all.iter().copied().map(Seen::from).collect());
        // Without the extension there is no answer, so X is asked.
        assert_eq!((covered(&island), full(&island), in_front(&[7])), (None, None, None));
        // Below it, and our own settings over it.
        set(&[(7, 0, 45, 1920, 1000, false, true), (std::process::id(), 700, 0, 600, 600, false, false)]);
        assert_eq!((covered(&island), full(&island)), (Some(false), Some(false)));
        assert_eq!((in_front(&[3, 7]), in_front(&[3])), (Some(true), Some(false)));
        // One that fills the screen counts only while nothing lies over it.
        let film = (8, 0, 0, 1920, 1080, true, true);
        set(&[(7, 0, 32, 1920, 1048, false, false), film]);
        assert_eq!((covered(&island), full(&island)), (Some(true), Some(true)));
        set(&[film, (7, 0, 32, 1920, 1048, false, false)]);
        assert_eq!(full(&island), Some(false));
        *WINDOWS.lock().unwrap() = None;
    }
}
