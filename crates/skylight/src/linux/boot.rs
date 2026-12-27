//! Starting up on Linux. One socket makes sure only one island runs, carries
//! what the hook program reports, and takes shortcuts from later starts.

use crate::sources::{Desktop, Event};
use crate::{app, config, connect, keys, sources};
use std::io::Write;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::Result;

/// Lines that start like this come from the island itself, not the hooks.
const OWN: &str = "skylight:";

static SOCKET: Mutex<Option<UnixListener>> = Mutex::new(None);
static QUIT: AtomicBool = AtomicBool::new(false);

/// One of the user's folders: as `name` says, or in its usual place.
pub fn folder(name: &str, usual: &str) -> PathBuf {
    let set = std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    set.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(usual))
}

/// The listening socket, for the thread that serves it.
pub fn socket() -> Option<UnixListener> {
    SOCKET.lock().unwrap().take()
}

pub fn asked_to_quit() -> bool {
    QUIT.load(Relaxed)
}

/// Acts on a line from another start of the island.
pub fn command(line: &[u8]) -> bool {
    let Some(text) = std::str::from_utf8(line).ok().and_then(|l| l.trim().strip_prefix(OWN)) else {
        return false;
    };
    if let Some(key) = text.strip_prefix("key ").and_then(|n| n.parse().ok()) {
        sources::post(Event::Desktop(Desktop::Key(key)));
    } else if text == "again" {
        sources::post(Event::Desktop(Desktop::Again));
    } else if text == "quit" {
        QUIT.store(true, Relaxed);
        // Wakes the loop.
        sources::post(Event::Volume);
    }
    true
}

/// Tells the running island something. False when none runs.
fn tell(what: &str) -> bool {
    let line = format!("{OWN}{what}\n");
    skylight_hook::open(line.trim_end()).is_some()
}

fn value(name: &str) -> Option<String> {
    let mut args = std::env::args().skip_while(|a| a != name);
    args.next()?;
    args.next()
}

pub fn main() -> Result<()> {
    // An update asks this before it installs a new version.
    if std::env::args().any(|a| a == "--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if std::env::args().any(|a| a == "--quit") {
        tell("quit");
        return Ok(());
    }
    if let Some(key) = value("--key") {
        // A shortcut with no island running does nothing.
        tell(&format!("key {key}"));
        return Ok(());
    }
    if std::env::args().any(|a| a == "--disconnect") {
        connect::leave();
        keys::forget(crate::config::Config::default().keys.len());
        sources::voice::forget();
        return Ok(());
    }
    if !connect::complete() {
        eprintln!("Skylight: skylight-hook is missing next to this program. Install it again.");
        return Ok(());
    }
    crate::thrift::start();
    let path = skylight_hook::socket();
    let again = std::env::args().any(|a| a == app::AGAIN);
    let start = Instant::now();
    while UnixStream::connect(&path).is_ok() {
        // After a restart the old process may still be on its way out.
        if !again {
            tell("again");
        }
        if !again || start.elapsed() > Duration::from_secs(5) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Left behind when a run ended badly.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    // The folder is private already; this covers the fallback one.
    let _ = std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600));
    *SOCKET.lock().unwrap() = Some(listener);
    config::adopt();
    let done = app::run();
    let _ = std::fs::remove_file(&path);
    let _ = std::io::stdout().flush();
    done
}
