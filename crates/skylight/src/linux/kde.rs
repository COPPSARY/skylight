//! What differs on KDE Plasma. Windows are told by a small script that the
//! island loads into KWin, shortcuts go to KGlobalAccel, and preferences are
//! read from Plasma's own files. Nothing has to be installed for any of it.

use crate::sources::{bus, post, Desktop, Event};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock};
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::zvariant::OwnedValue;
use zbus::MatchRule;

/// Whether this is a Plasma session.
pub fn session() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|v| v.split(':').any(|d| d == "KDE"))
}

/// A connection for everything asked from here.
fn link() -> Option<&'static Connection> {
    static LINK: OnceLock<Option<Connection>> = OnceLock::new();
    LINK.get_or_init(bus::session).as_ref()
}

// Windows.

const KWIN: &str = "org.kde.KWin";
const PATH: &str = "/io/github/coppsary/Skylight/KWin";
const FACE: &str = "io.github.coppsary.Skylight.KWin";
/// The name KWin knows the running script by.
const SCRIPT: &str = "skylight-windows";

/// A window as KWin has it, which is not in pixels when the screen is scaled.
type Window = (u32, f64, f64, f64, f64, bool, bool);

/// A window in pixels: as `desk` keeps them.
pub type Told = (u32, i32, i32, i32, i32, bool, bool);

/// The unique name of KWin. Only it is listened to.
static OWNER: Mutex<String> = Mutex::new(String::new());
/// Processes with a window anywhere, also minimized or on another desktop.
static PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Reads what the script tells. `pixels` is how wide X says the screens are,
/// which gives the scale.
fn read(told: &str, pixels: i32) -> Option<(Vec<Told>, Vec<u32>)> {
    let all: serde_json::Value = serde_json::from_str(told).ok()?;
    let screen: [f64; 4] = serde_json::from_value(all.get("screen")?.clone()).ok()?;
    let windows: Vec<Window> = serde_json::from_value(all.get("windows")?.clone()).ok()?;
    let pids: Vec<u32> = serde_json::from_value(all.get("pids")?.clone()).ok()?;
    let scale = if screen[2] > 0.0 && pixels > 0 { f64::from(pixels) / screen[2] } else { 1.0 };
    let px = |v: f64| (v * scale).round() as i32;
    let windows = windows
        .into_iter()
        .map(|(pid, x, y, w, h, full, front)| (pid, px(x - screen[0]), px(y - screen[1]), px(w), px(h), full, front))
        .collect();
    Some((windows, pids))
}

struct Listener(fn(Option<Vec<Told>>));

#[zbus::interface(name = "io.github.coppsary.Skylight.KWin")]
impl Listener {
    fn windows(&self, told: &str, #[zbus(header)] header: zbus::message::Header<'_>) {
        if header.sender().is_none_or(|s| s.as_str() != *OWNER.lock().unwrap()) {
            return;
        }
        if let Some((windows, pids)) = read(told, crate::launch::width().unwrap_or(0)) {
            *PIDS.lock().unwrap() = pids;
            (self.0)(Some(windows));
        }
    }
}

fn scripting(bus: &Connection) -> Option<Proxy<'static>> {
    Proxy::new(bus, KWIN, "/Scripting", "org.kde.kwin.Scripting").ok()
}

/// Loads `code` into KWin under `name` and runs it.
fn run(bus: &Connection, name: &str, code: &str) -> Option<PathBuf> {
    // Private to the user, so nothing else can change what KWin reads.
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let file = folder.join(format!("{name}.js"));
    std::fs::write(&file, code).ok()?;
    let kwin = scripting(bus)?;
    // Left there if an earlier run ended badly.
    let _ = kwin.call_method("unloadScript", &(name,));
    let id: i32 = kwin.call("loadScript", &(file.to_str()?, name)).ok()?;
    if id < 0 {
        return None;
    }
    kwin.call_method("start", &()).ok()?;
    Some(file)
}

/// Follows the windows from now on, and passes them to `keep`. None means
/// that nothing is known.
pub fn watch(keep: fn(Option<Vec<Told>>)) {
    std::thread::spawn(move || {
        // Its own connection, as the script sends to this one.
        let bus = zbus::blocking::connection::Builder::session().ok()?.serve_at(PATH, Listener(keep)).ok()?.build().ok()?;
        let name = bus.unique_name()?.to_string();
        let code = format!(
            "const TO = '{name}', PATH = '{PATH}', FACE = '{FACE}';\n{}",
            include_str!("windows.kwin.js")
        );
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .ok()?
            .member("NameOwnerChanged")
            .ok()?
            .add_arg(KWIN)
            .ok()?
            .build();
        // Listens before looking, so a restart of KWin is not missed.
        let asked = link()?;
        let news = MessageIterator::for_match_rule(rule, asked, Some(8)).ok()?;
        let load = |owner: String| {
            let there = !owner.is_empty();
            *OWNER.lock().unwrap() = owner;
            // KWin can be too busy to answer while the user signs in.
            let done = there && (0..5).any(|again| {
                std::thread::sleep(Duration::from_secs(again));
                run(asked, SCRIPT, &code).is_some()
            });
            if !done {
                keep(None);
            }
        };
        let owner = zbus::blocking::fdo::DBusProxy::new(asked).ok()?.get_name_owner(KWIN.try_into().ok()?);
        load(owner.map(|o| o.to_string()).unwrap_or_default());
        for message in news.flatten() {
            let (_, _, new) = message.body().deserialize::<(String, String, String)>().ok()?;
            load(new);
        }
        // The connection has to live as long as the script reports to it.
        drop(bus);
        Some(())
    });
}

/// Takes the script out of KWin.
pub fn unwatch() {
    if let Some(kwin) = link().and_then(scripting) {
        let _ = kwin.call_method("unloadScript", &(SCRIPT,));
    }
    if let Some(folder) = std::env::var_os("XDG_RUNTIME_DIR") {
        let _ = std::fs::remove_file(PathBuf::from(folder).join(format!("{SCRIPT}.js")));
    }
}

/// Brings up a window of the first of `pids` that has one. False if none has.
pub fn raise(pids: &[u32]) -> bool {
    let known = PIDS.lock().unwrap();
    if !pids.iter().any(|p| known.contains(p)) {
        return false;
    }
    drop(known);
    let code = format!("const PIDS = {pids:?};\n{}", include_str!("raise.kwin.js"));
    std::thread::spawn(move || {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("skylight-raise-{}", NEXT.fetch_add(1, Relaxed));
        let bus = link()?;
        let file = run(bus, &name, &code)?;
        // KWin reads and runs it a little later.
        std::thread::sleep(Duration::from_millis(500));
        let _ = scripting(bus)?.call_method("unloadScript", &(name.as_str(),));
        std::fs::remove_file(file).ok()
    });
    true
}

// Shortcuts.

const COMPONENT: &str = "skylight";
/// Set now, and as given here rather than as saved before.
const SET: u32 = 2 | 4;

/// Reads "Ctrl+Alt+I" into the number Qt has for it. Needs at least one of
/// Ctrl, Alt or Win.
fn code(text: &str) -> Option<i32> {
    let (mut held, mut key, mut strong) = (0, None, false);
    for part in text.split('+').map(|p| p.trim().to_uppercase()) {
        match part.as_str() {
            "CTRL" => (held, strong) = (held | 0x0400_0000, true),
            "ALT" => (held, strong) = (held | 0x0800_0000, true),
            "WIN" => (held, strong) = (held | 0x1000_0000, true),
            "SHIFT" => held |= 0x0200_0000,
            "SPACE" => key = Some(0x20),
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => key = Some(i32::from(p.as_bytes()[0])),
            p => {
                let n: i32 = p.strip_prefix('F')?.parse().ok().filter(|n| (1..=24).contains(n))?;
                key = Some(0x0100_0030 + n - 1);
            }
        }
    }
    key.filter(|_| strong).map(|k| held | k)
}

fn accel(bus: &Connection) -> Option<Proxy<'static>> {
    Proxy::new(bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel").ok()
}

/// Posts shortcut 1, 2, 3… when KDE says it was pressed.
fn listen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let Some(bus) = bus::session() else { return };
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.kde.kglobalaccel.Component")
            .and_then(|b| b.member("globalShortcutPressed"))
            .and_then(|b| b.path(format!("/component/{COMPONENT}")));
        let Ok(rule) = rule else { return };
        // Listening before any key is set, so no press is lost.
        let Ok(news) = MessageIterator::for_match_rule(rule.build(), &bus, Some(8)) else { return };
        std::thread::spawn(move || {
            for message in news.flatten() {
                let pressed = message.body().deserialize::<(String, String, i64)>();
                let id = pressed.ok().and_then(|p| p.1.strip_prefix("skylight-")?.parse().ok());
                if let Some(id) = id {
                    post(Event::Desktop(Desktop::Key(id)));
                }
            }
        });
    });
}

/// Adds `keys` as shortcuts and returns those that could not be.
pub fn set_keys(keys: &[String]) -> Vec<String> {
    listen();
    let accel = link().and_then(accel);
    let mut taken = vec![];
    for (i, text) in keys.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
        let done = accel.as_ref().zip(code(text)).is_some_and(|(accel, key)| {
            let (action, shown) = (format!("skylight-{}", i + 1), format!("Skylight {}", i + 1));
            let id = [COMPONENT, &action, "Skylight", &shown];
            accel.call_method("doRegister", &(&id[..],)).is_ok()
                && accel.call::<_, _, Vec<i32>>("setShortcut", &(&id[..], &[key][..], SET)).is_ok_and(|got| got.contains(&key))
        });
        if !done {
            taken.push(text.clone());
        }
    }
    taken
}

pub fn clear_keys(count: usize) {
    let Some(accel) = link().and_then(accel) else { return };
    for i in 1..=count {
        let _ = accel.call_method("unregister", &(COMPONENT, format!("skylight-{i}")));
    }
}

// Preferences.

/// A settings file of Plasma, or nothing.
fn file(name: &str) -> String {
    let folder = crate::boot::folder("XDG_CONFIG_HOME", ".config");
    std::fs::read_to_string(folder.join(name)).unwrap_or_default()
}

/// Every value of `key`, with the group it is in.
fn values<'a>(text: &'a str, key: &str) -> HashMap<&'a str, &'a str> {
    let mut group = "";
    let mut all = HashMap::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            group = line;
        } else if let Some((_, value)) = line.split_once('=').filter(|(k, _)| k.trim() == key) {
            all.insert(group, value.trim());
        }
    }
    all
}

/// How the connected touchpads scroll, as KWin has it. None without one, or
/// if KWin does not say, as on X11.
fn touchpads() -> Option<bool> {
    const DEVICES: &str = "/org/kde/KWin/InputDevice";
    let link = link()?;
    let all = |path: &str, face: &str| -> Option<HashMap<String, OwnedValue>> {
        let face = &(face,);
        link.call_method(Some(KWIN), path, Some("org.freedesktop.DBus.Properties"), "GetAll", face).ok()?.body().deserialize().ok()
    };
    let names = all(DEVICES, "org.kde.KWin.InputDeviceManager")?.remove("devicesSysNames")?;
    let mut natural = None;
    for name in Vec::<String>::try_from(names).ok()? {
        let device = all(&format!("{DEVICES}/{name}"), "org.kde.KWin.InputDevice")?;
        let is = |what: &str| device.get(what).and_then(bus::yes) == Some(true);
        if is("touchpad") {
            natural = Some(natural == Some(true) || is("naturalScroll"));
        }
    }
    natural
}

/// Plasma starts out without natural scrolling, and keeps what each touchpad
/// is set to.
pub fn natural_scroll() -> bool {
    if let Some(natural) = touchpads() {
        return natural;
    }
    let touchpad = |group: &str| group.to_lowercase().contains("touchpad");
    values(&file("kcminputrc"), "NaturalScroll").iter().any(|(g, v)| touchpad(g) && *v == "true")
}

pub fn animations_on() -> bool {
    let text = file("kdeglobals");
    let factor = values(&text, "AnimationDurationFactor").get("[KDE]").and_then(|v| v.parse::<f32>().ok());
    factor != Some(0.0)
}

/// As the panel clock is set, or else as the language writes time.
pub fn twelve_hours() -> bool {
    let panel = file("plasma-org.kde.plasma.desktop-appletsrc");
    let set = values(&panel, "use24hFormat");
    if set.values().any(|v| *v == "0") {
        return true;
    }
    if set.values().any(|v| *v == "2") {
        return false;
    }
    let language = ["LC_ALL", "LC_TIME", "LANG"].iter().find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()));
    language.is_some_and(|l| l.starts_with("en_US"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_become_qt_keys() {
        assert_eq!(code("Ctrl+Alt+I"), Some(0x0C00_0049));
        assert_eq!(code("win + shift + f5"), Some(0x1300_0034));
        for bad in ["I", "Shift+I", "Ctrl+", "Ctrl+Alt+Nope", ""] {
            assert_eq!(code(bad), None, "{bad}");
        }
    }

    #[test]
    fn windows_are_told_in_pixels() {
        let told = r#"{"screen":[0,0,1280,720],"windows":[[7,0,30.5,1280,600,false,true]],"pids":[7,8]}"#;
        assert_eq!(read(told, 1920), Some((vec![(7, 0, 46, 1920, 900, false, true)], vec![7, 8])));
        // Without a width from X, as they are.
        assert_eq!(read(told, 0).unwrap().0[0].3, 1280);
        assert_eq!(read("{}", 1920), None);
    }

    #[test]
    fn settings_files_are_read_by_group() {
        let text = "[KDE]\nAnimationDurationFactor=0\n[Libinput][1][2][X Touchpad]\nNaturalScroll=true\n";
        assert_eq!(values(text, "AnimationDurationFactor").get("[KDE]"), Some(&"0"));
        assert_eq!(values(text, "NaturalScroll").get("[Libinput][1][2][X Touchpad]"), Some(&"true"));
    }
}
