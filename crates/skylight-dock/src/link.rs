//! The line to Skylight, which started this program and talks with it over its
//! standard input and output. When Skylight ends it hangs up, and the dock ends too.

use crate::event::{post, Event};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT};

/// What this plugin is called in Skylight.
const NAME: &str = "skylight-dock";
/// How long the dock may take to end once nobody is there any more.
const PATIENCE: Duration = Duration::from_millis(1200);
/// Ending with this code asks Skylight to start the dock again.
pub const AGAIN: i32 = 10;

static OUT: OnceLock<Sender<Value>> = OnceLock::new();

/// Whether Skylight started this program.
pub fn called() -> bool {
    std::env::var_os("SKYLIGHT_PLUGIN_ID").is_some_and(|id| id == NAME)
}

/// Begins to listen and to speak, each on a thread that waits.
pub fn start() {
    for end in [std::io::stdin().as_raw_handle(), std::io::stdout().as_raw_handle()] {
        // An app that is opened from the dock must not hold on to the line.
        let _ = unsafe { SetHandleInformation(HANDLE(end), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
    }
    // Nor think that it is a plugin itself.
    for name in ["SKYLIGHT_PLUGIN_ID", "SKYLIGHT_PLUGIN_DIR"] {
        unsafe { std::env::remove_var(name) };
    }
    let (send, get) = channel::<Value>();
    let _ = OUT.set(send);
    let small = || std::thread::Builder::new().stack_size(128 << 10);
    let _ = small().name("ask".into()).spawn(move || {
        let mut out = std::io::stdout().lock();
        for v in get {
            if writeln!(out, "{v}").and_then(|_| out.flush()).is_err() {
                return;
            }
        }
    });
    let _ = small().name("hear".into()).spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            crate::others::relay(&line);
            if let Some(event) = heard(&line) {
                post(event);
            }
        }
        post(Event::Over);
        std::thread::sleep(PATIENCE);
        // It hangs. The taskbar comes back all the same.
        crate::bar::restore();
        std::process::exit(1);
    });
    ask(json!({ "ask": "hello" }));
}

fn heard(line: &str) -> Option<Event> {
    let mut v: Value = serde_json::from_str(line).ok()?;
    if let Some(what) = v["do"].as_str() {
        return Some(Event::Do(what.into()));
    }
    let about = v["tell"].as_str()?.to_string();
    Some(Event::Told(about, v["is"].take()))
}

/// Says something to Skylight. Never waits for it.
pub fn ask(v: Value) {
    if let Some(out) = OUT.get() {
        let _ = out.send(v);
    }
}

/// Shows something on the island.
pub fn alert(title: &str, text: &str, icon: &str, action: Option<&str>) {
    let mut v = json!({ "from": NAME, "about": title, "title": title, "text": text, "icon": icon });
    if let Some(a) = action {
        v["action"] = json!(a);
    }
    ask(json!({ "ask": "alert", "alert": v }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_skylight_says_is_understood() {
        assert!(matches!(heard(r#"{"do":"undo"}"#), Some(Event::Do(w)) if w == "undo"));
        assert!(matches!(heard(r#"{"tell":"timer","is":{"until":5}}"#), Some(Event::Told(a, v)) if a == "timer" && v["until"] == 5));
        for odd in ["", "nonsense", "[]", "{}", r#"{"tell":5}"#] {
            assert!(heard(odd).is_none(), "{odd}");
        }
    }
}
