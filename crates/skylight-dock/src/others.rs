//! Docks on the other screens. Each is a program of its own that belongs to this one,
//! so that trouble there stays there. They talk like this one and Skylight do, and
//! what they ask Skylight goes through here.

use crate::event::{post, Event};
use crate::{link, stage};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

struct Other {
    screen: String,
    child: Child,
    to: ChildStdin,
}

struct All {
    docks: Vec<Other>,
    /// What was told last, for one that comes later.
    told: Vec<(String, String)>,
    /// When some of them ended by themselves.
    fell: Vec<Instant>,
}

static ALL: Mutex<All> = Mutex::new(All { docks: vec![], told: vec![], fell: vec![] });

/// Only this much is for them. The rest is shown on the main screen.
const FOR_ALL: [&str; 3] = ["settings", "theme", "ai"];
/// So many may end by themselves within a minute.
const FALLS: usize = 3;

fn all() -> std::sync::MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

/// One on each of the other screens, or none.
pub fn set(on: bool) {
    if stage::beside() {
        return;
    }
    let want = if on { stage::others() } else { vec![] };
    stage::share(!want.is_empty());
    let mut all = all();
    let mut fell = 0;
    all.docks.retain_mut(|d| {
        let ended = d.child.try_wait().ok().flatten();
        // It ends by itself with this code to begin again, as the screen changed.
        fell += ended.is_some_and(|e| !matches!(e.code(), Some(0 | link::AGAIN))) as usize;
        // One that is not wanted ends as its line does.
        ended.is_none() && want.contains(&d.screen)
    });
    all.fell.retain(|f| f.elapsed() < Duration::from_secs(60));
    all.fell.extend((0..fell).map(|_| Instant::now()));
    if all.fell.len() >= FALLS {
        return;
    }
    for screen in want {
        if all.docks.iter().any(|d| d.screen == screen) {
            continue;
        }
        let Ok(mut dock) = start(&screen) else { continue };
        for (_, line) in &all.told {
            let _ = writeln!(dock.to, "{line}");
        }
        all.docks.push(dock);
    }
}

fn start(screen: &str) -> std::io::Result<Other> {
    let mut child = Command::new(std::env::current_exe()?).args(["beside", screen])
        .creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let missing = || std::io::Error::other("no pipe");
    let to = child.stdin.take().ok_or_else(missing)?;
    let from = child.stdout.take().ok_or_else(missing)?;
    std::thread::Builder::new().stack_size(128 << 10).spawn(move || {
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            match v["ask"].as_str() {
                Some("pins") => post(Event::Pins),
                Some("hello") | None => {}
                Some(_) => link::ask(v),
            }
        }
        // It takes a moment until it is known how it ended.
        std::thread::sleep(Duration::from_millis(300));
        post(Event::Other);
    })?;
    Ok(Other { screen: screen.into(), child, to })
}

fn tell(all: &mut All, line: &str) {
    for d in &mut all.docks {
        let _ = writeln!(d.to, "{line}").and_then(|_| d.to.flush());
    }
}

/// Tells them what Skylight said, if it is for them.
pub fn relay(line: &str) {
    if stage::beside() {
        return;
    }
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    let mut all = all();
    if let Some(about) = v["tell"].as_str().filter(|a| FOR_ALL.contains(a)) {
        all.told.retain(|t| t.0 != about);
        all.told.push((about.into(), line.into()));
        tell(&mut all, line);
    } else if v["do"].is_string() {
        tell(&mut all, line);
    }
}

pub fn tell_pins() {
    if !stage::beside() {
        tell(&mut all(), r#"{"tell":"pins","is":null}"#);
    }
}
