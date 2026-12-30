//! What differs on Hyprland. Windows, focus and preferences come from
//! Hyprland's own Unix sockets (`.socket.sock` and `.socket2.sock`), and
//! shortcuts use its runtime binds. Nothing has to be installed for any of it.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

/// A window in pixels: as `desk` keeps them.
pub type Told = (u32, i32, i32, i32, i32, bool, bool);

/// Whether this is a Hyprland session.
pub fn session() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|s| !s.is_empty())
}

fn socket(name: &str) -> Option<PathBuf> {
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|s| !s.is_empty())?;
    let sig = std::path::PathBuf::from(sig);
    for base in [std::env::var_os("XDG_RUNTIME_DIR"), Some("/tmp".into())].into_iter().flatten() {
        let path = PathBuf::from(base).join("hypr").join(&sig).join(name);
        if path.exists() {
            return Some(path);
        }
    }
    None
}

fn request(command: &str) -> Option<String> {
    let path = socket(".socket.sock")?;
    let mut stream = UnixStream::connect(path).ok()?;
    let timeout = Some(Duration::from_millis(500));
    stream.set_read_timeout(timeout).ok();
    stream.set_write_timeout(timeout).ok();
    stream.write_all(command.as_bytes()).ok()?;
    let mut out = String::new();
    stream.read_to_string(&mut out).ok()?;
    Some(out)
}

fn accepted(command: &str) -> bool {
    request(command).is_some_and(|r| r.trim() == "ok")
}

/// Whether this Hyprland is set up in Lua, as current ones are. It then takes
/// commands in Lua only, and has no `keyword`.
fn lua() -> bool {
    accepted("/eval return true")
}

/// Text as Lua reads it between quotes.
fn lua_text(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}

/// Processes with a window anywhere, also on another workspace.
static PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// Set when the island leaves so the event reader stops.
static STOPPING: AtomicBool = AtomicBool::new(false);

/// Reads Hyprland's JSON replies into pixel rects and all known window PIDs.
/// `pixels` is how wide X says the screens are, which gives the scale.
fn read(monitors: &str, clients: &str, active: &str, pixels: i32) -> Option<(Vec<Told>, Vec<u32>)> {
    let monitors: Vec<serde_json::Value> = serde_json::from_str(monitors).ok()?;
    let clients: Vec<serde_json::Value> = serde_json::from_str(clients).ok()?;
    let active_addr = serde_json::from_str::<serde_json::Value>(active)
        .ok()
        .and_then(|v| v.get("address")?.as_str().map(str::to_string))
        .filter(|a| !a.is_empty() && a != "0x0");

    let mut min_x = f64::MAX;
    let mut min_y = f64::MAX;
    let mut max_x = f64::MIN;
    let mut active_ws = HashSet::new();
    let mut active_special = HashSet::new();

    for m in &monitors {
        let x = m.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let y = m.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let w = m.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let s = m.get("scale").and_then(|v| v.as_f64()).filter(|&s| s > 0.0).unwrap_or(1.0);
        let lw = w / s;
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x + lw);
        if let Some(id) = m.get("activeWorkspace").and_then(|w| w.get("id")).and_then(|v| v.as_i64()) {
            active_ws.insert(id);
        }
        if let Some(name) = m
            .get("specialWorkspace")
            .and_then(|w| w.get("name"))
            .and_then(|v| v.as_str())
            .filter(|n| !n.is_empty())
        {
            active_special.insert(name.to_string());
        }
    }
    if min_x == f64::MAX {
        (min_x, min_y, max_x) = (0.0, 0.0, 0.0);
    }
    let span = max_x - min_x;
    let scale = if span > 0.0 && pixels > 0 { f64::from(pixels) / span } else { 1.0 };
    let px = |v: f64| (v * scale).round() as i32;

    let mut pids = Vec::new();
    let mut seen = Vec::<(i64, Told)>::new();

    for c in &clients {
        let pid = c.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if pid == 0 {
            continue;
        }
        if !pids.contains(&pid) {
            pids.push(pid);
        }
        let mapped = c.get("mapped").and_then(|v| v.as_bool()).unwrap_or(true);
        let hidden = c.get("hidden").and_then(|v| v.as_bool()).unwrap_or(false);
        let visible = c.get("visible").and_then(|v| v.as_bool()).unwrap_or(true);
        if !mapped || hidden || !visible {
            continue;
        }
        let ws = c.get("workspace");
        let ws_id = ws.and_then(|w| w.get("id")).and_then(|v| v.as_i64());
        let ws_name = ws.and_then(|w| w.get("name")).and_then(|v| v.as_str()).unwrap_or("");
        let on_screen = ws_id.is_some_and(|id| active_ws.contains(&id))
            || (!ws_name.is_empty() && active_special.contains(ws_name));
        if !on_screen {
            continue;
        }
        let Some(at) = c.get("at").and_then(|v| v.as_array()).filter(|a| a.len() == 2) else { continue };
        let Some(size) = c.get("size").and_then(|v| v.as_array()).filter(|a| a.len() == 2) else { continue };
        let (x, y) = (at[0].as_f64().unwrap_or(0.0), at[1].as_f64().unwrap_or(0.0));
        let (w, h) = (size[0].as_f64().unwrap_or(0.0), size[1].as_f64().unwrap_or(0.0));
        // Hyprland: 0 = none, 1 = maximized, 2 = fullscreen, 3 = fullscreen+maximized.
        let full = c.get("fullscreen").and_then(|v| v.as_u64()).unwrap_or(0) >= 2;
        let addr = c.get("address").and_then(|v| v.as_str());
        let front = active_addr.as_deref().is_some_and(|a| addr == Some(a));
        let order = c.get("focusHistoryID").and_then(|v| v.as_i64()).unwrap_or(i64::MAX);
        seen.push((order, (pid, px(x - min_x), px(y - min_y), px(w), px(h), full, front)));
    }

    // `desk` expects the front-most window last.
    seen.sort_by(|a, b| b.0.cmp(&a.0));
    let windows = seen.into_iter().map(|(_, w)| w).collect();
    Some((windows, pids))
}

fn query() -> Option<(Vec<Told>, Vec<u32>)> {
    let monitors = request("j/monitors")?;
    let clients = request("j/clients")?;
    let active = request("j/activewindow").unwrap_or_else(|| "{}".to_string());
    read(&monitors, &clients, &active, crate::launch::width().unwrap_or(0))
}

fn relevant(line: &str) -> bool {
    let Some((event, _)) = line.split_once(">>") else { return false };
    matches!(
        event,
        "openwindow"
            | "closewindow"
            | "activewindow"
            | "activewindowv2"
            | "movewindow"
            | "movewindowv2"
            | "fullscreen"
            | "workspace"
            | "workspacev2"
            | "activespecial"
            | "focusedmon"
            | "changefloatingmode"
            | "monitoradded"
            | "monitorremoved"
            | "configreloaded"
    )
}

/// Disables Hyprland blur, shadow and border on the little window that holds
/// the keyboard, and on the island where it is an X window. The settings window
/// keeps the look of every other window.
fn apply_rules() {
    let title = "^Skylight( keyboard)?$";
    let lua = format!("hl.window_rule({{ match = {{ title = \"{title}\" }}, no_blur = true, no_shadow = true, border_size = 0, pin = true }})");
    if accepted(&format!("/eval {lua}")) {
        return;
    }
    for rule in ["noblur", "noshadow", "noborder", "pin"] {
        let _ = request(&format!("/keyword windowrule {rule}, title:{title}"));
    }
}

/// Follows the windows from now on, and passes them to `keep`. None means
/// that nothing is known.
pub fn watch(keep: fn(Option<Vec<Told>>)) {
    STOPPING.store(false, Relaxed);
    std::thread::spawn(move || {
        apply_rules();
        let report = || match query() {
            Some((windows, pids)) => {
                *PIDS.lock().unwrap() = pids;
                keep(Some(windows));
            }
            None => keep(None),
        };
        report();
        let Some(path) = socket(".socket2.sock") else { return };
        let Ok(stream) = UnixStream::connect(path) else { return };
        let reader = BufReader::new(stream);
        for line in reader.lines() {
            if STOPPING.load(Relaxed) {
                break;
            }
            let Ok(line) = line else { break };
            // Loading its settings afresh drops what was added while it ran.
            if line.starts_with("configreloaded>>") {
                apply_rules();
                let mut keys = KEYS.lock().unwrap();
                keys.old.clear();
                bind(&mut keys);
            }
            if relevant(&line) {
                report();
            }
        }
        keep(None);
    });
}

/// Stops following as the island leaves.
pub fn unwatch() {
    STOPPING.store(true, Relaxed);
}

/// Brings up a window of the first of `pids` that has one. False if none has.
pub fn raise(pids: &[u32]) -> bool {
    let known = PIDS.lock().unwrap();
    let Some(&pid) = pids.iter().find(|p| known.contains(p)) else {
        return false;
    };
    drop(known);
    if lua() {
        accepted(&format!("/dispatch hl.dsp.focus({{ window = \"pid:{pid}\" }})"))
    } else {
        accepted(&format!("/dispatch focuswindow pid:{pid}"))
    }
}

// Preferences.

fn option_bool(name: &str) -> Option<bool> {
    let reply = request(&format!("j/getoption {name}"))?;
    let json: serde_json::Value = serde_json::from_str(&reply).ok()?;
    json.get("bool").and_then(|v| v.as_bool()).or_else(|| json.get("int").and_then(|v| v.as_i64()).map(|n| n != 0))
}

pub fn natural_scroll() -> bool {
    option_bool("input:touchpad:natural_scroll").unwrap_or(false)
}

pub fn animations_on() -> bool {
    option_bool("animations:enabled").unwrap_or(true)
}

// Shortcuts.

/// Reads "Ctrl+Alt+I" into the keys held and the one pressed, as Hyprland
/// names them. Needs at least one of Ctrl, Alt or Win.
fn parse_key(text: &str) -> Option<(Vec<&'static str>, String)> {
    let (mut mods, mut key, mut strong) = (Vec::new(), None, false);
    for part in text.split('+').map(|p| p.trim().to_uppercase()) {
        match part.as_str() {
            "CTRL" => {
                mods.push("CTRL");
                strong = true;
            }
            "ALT" => {
                mods.push("ALT");
                strong = true;
            }
            "WIN" => {
                mods.push("SUPER");
                strong = true;
            }
            "SHIFT" => mods.push("SHIFT"),
            "SPACE" => key = Some("space".to_string()),
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => key = Some(p.to_string()),
            p => {
                let n: u32 = p.strip_prefix('F')?.parse().ok().filter(|n| (1..=24).contains(n))?;
                key = Some(format!("F{n}"));
            }
        }
    }
    key.filter(|_| strong).map(|k| (mods, k))
}

/// Who already answers to these keys, going by Hyprland's list of binds:
/// whether anyone else does, and whether Skylight does.
fn holders(binds: &str, held: &[&str], key: &str) -> (bool, bool) {
    let bits = |m: &&str| match *m {
        "SHIFT" => 1,
        "CTRL" => 4,
        "ALT" => 8,
        "SUPER" => 64,
        _ => 0,
    };
    let mask = held.iter().map(bits).fold(0u64, |all, one| all | one);
    let binds: Vec<serde_json::Value> = serde_json::from_str(binds).unwrap_or_default();
    let (mut others, mut ours) = (false, false);
    for bind in &binds {
        let text = |name: &str| bind.get(name).and_then(|v| v.as_str()).unwrap_or("");
        let same = bind.get("modmask").and_then(|v| v.as_u64()) == Some(mask) && text("key").eq_ignore_ascii_case(key);
        // Those in a submap only answer while it is open.
        if !same || !text("submap").is_empty() {
            continue;
        }
        let mine = text("description").starts_with("Skylight ")
            || (text("arg").contains("skylight") && text("arg").contains(" --key "));
        if mine {
            ours = true;
        } else {
            others = true;
        }
    }
    (others, ours)
}

struct Keys {
    /// What the settings ask for, to be added again when Hyprland forgets.
    wanted: Vec<String>,
    /// Those bound in the older way, which only their keys can take back.
    old: Vec<String>,
}

static KEYS: Mutex<Keys> = Mutex::new(Keys { wanted: Vec::new(), old: Vec::new() });

/// Registers `keys` as runtime Hyprland binds calling `skylight --key N`.
/// Returns those that could not be bound.
pub fn set_keys(keys: &[String]) -> Vec<String> {
    let mut known = KEYS.lock().unwrap();
    known.wanted = keys.to_vec();
    bind(&mut known)
}

/// Binds the wanted shortcuts afresh and returns those that could not be.
fn bind(keys: &mut Keys) -> Vec<String> {
    let lua = lua();
    unbind(keys, lua);
    let Ok(exe) = std::env::current_exe() else { return vec![] };
    let exe = crate::keys::quoted(&exe.to_string_lossy());
    let binds = request("j/binds").unwrap_or_default();
    let mut taken = vec![];
    for (i, text) in keys.wanted.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
        let number = i + 1;
        let Some((held, key)) = parse_key(text) else {
            taken.push(text.clone());
            continue;
        };
        // Hyprland would run both, so one that is in use is left alone.
        let (others, ours) = holders(&binds, &held, &key);
        let command = format!("{exe} --key {number}");
        let done = !others
            && if lua {
                let spec = lua_text(&format!("{} + {key}", held.join(" + ")));
                accepted(&format!(
                    "/eval skylight_keys[{number}] = hl.bind({spec}, hl.dsp.exec_cmd({}), {{ description = \"Skylight {number}\" }})",
                    lua_text(&command)
                ))
            } else {
                let spec = format!("{}, {key}", held.join(" "));
                // Left by a run that did not end well.
                if ours {
                    let _ = request(&format!("/keyword unbind {spec}"));
                }
                let done = accepted(&format!("/keyword bind {spec}, exec, {command}"));
                if done {
                    keys.old.push(spec);
                }
                done
            };
        if !done {
            taken.push(text.clone());
        }
    }
    taken
}

fn unbind(keys: &mut Keys, lua: bool) {
    if lua {
        // Kept in Hyprland, so that those of a run that did not end well go too.
        let _ = request("/eval for _, b in pairs(skylight_keys or {}) do b:remove() end skylight_keys = {}");
    }
    for spec in keys.old.drain(..) {
        let _ = request(&format!("/keyword unbind {spec}"));
    }
}

pub fn clear_keys(_count: usize) {
    let mut known = KEYS.lock().unwrap();
    known.wanted.clear();
    unbind(&mut known, lua());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_become_hyprland_binds() {
        assert_eq!(parse_key("Ctrl+Alt+I"), Some((vec!["CTRL", "ALT"], "I".into())));
        assert_eq!(parse_key("win + shift + f5"), Some((vec!["SUPER", "SHIFT"], "F5".into())));
        assert_eq!(parse_key("Ctrl+Space"), Some((vec!["CTRL"], "space".into())));
        for bad in ["I", "Shift+I", "Ctrl+", "Ctrl+Alt+Nope", ""] {
            assert_eq!(parse_key(bad), None, "{bad}");
        }
        assert_eq!(lua_text(r#"'/a "b"\c' --key 1"#), r#""'/a \"b\"\\c' --key 1""#);
    }

    #[test]
    fn shortcuts_in_use_are_found() {
        let binds = r#"[
            {"modmask":12,"submap":"","key":"i","description":"","arg":"firefox"},
            {"modmask":64,"submap":"","key":"K","description":"Skylight 2","arg":"7"},
            {"modmask":64,"submap":"","key":"J","description":"","arg":"'/usr/bin/skylight' --key 3"},
            {"modmask":4,"submap":"resize","key":"R","description":"","arg":"x"}
        ]"#;
        assert_eq!(holders(binds, &["CTRL", "ALT"], "I"), (true, false));
        assert_eq!(holders(binds, &["CTRL"], "I"), (false, false));
        assert_eq!(holders(binds, &["SUPER"], "K"), (false, true));
        assert_eq!(holders(binds, &["SUPER"], "J"), (false, true));
        assert_eq!(holders(binds, &["CTRL"], "R"), (false, false));
        assert_eq!(holders("not a list", &["CTRL"], "R"), (false, false));
    }

    #[test]
    fn windows_are_read_and_sorted_front_last() {
        let monitors = r#"[{"x":0,"y":0,"width":1920,"height":1080,"scale":1,"activeWorkspace":{"id":1},"specialWorkspace":{"name":""}}]"#;
        let clients = r#"[
            {"address":"0x1","mapped":true,"hidden":false,"visible":true,"at":[100,20],"size":[800,1000],"workspace":{"id":1,"name":"1"},"pid":10,"fullscreen":0,"focusHistoryID":1},
            {"address":"0x2","mapped":true,"hidden":false,"visible":true,"at":[920,20],"size":[800,1000],"workspace":{"id":1,"name":"1"},"pid":20,"fullscreen":2,"focusHistoryID":0},
            {"address":"0x3","mapped":true,"hidden":false,"visible":true,"at":[0,0],"size":[1920,1080],"workspace":{"id":2,"name":"2"},"pid":30,"fullscreen":0,"focusHistoryID":2}
        ]"#;
        let active = r#"{"address":"0x2"}"#;
        let (windows, pids) = read(monitors, clients, active, 1920).unwrap();
        assert_eq!(pids, vec![10, 20, 30]);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0], (10, 100, 20, 800, 1000, false, false));
        assert_eq!(windows[1], (20, 920, 20, 800, 1000, true, true));
    }

    #[test]
    fn events_are_filtered() {
        assert!(relevant("openwindow>>0x1,1,kitty,term"));
        assert!(relevant("activewindow>>kitty,term"));
        assert!(relevant("fullscreen>>1"));
        assert!(!relevant("windowtitle>>0x1"));
    }
}
