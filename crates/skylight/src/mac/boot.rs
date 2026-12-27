//! Starting up on a Mac.

use crate::{app, autostart, config, connect, sources, window};
use std::path::PathBuf;
use windows::core::Result;

/// Where programs keep their files.
pub fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support")
}

/// The island's own folder in there.
pub fn own() -> PathBuf {
    folder().join("Skylight")
}

/// Only one island runs for each user. A second start asks the first to open
/// its settings.
pub fn main() -> Result<()> {
    // An update asks this before it installs a new version.
    if std::env::args().any(|a| a == "--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if std::env::args().any(|a| a == "--disconnect") {
        connect::leave();
        sources::voice::forget();
        autostart::set(false);
        return Ok(());
    }
    std::fs::create_dir_all(own())?;
    let lock = std::fs::File::create(own().join("lock"))?;
    // After a restart the old process may still be on its way out.
    let again = std::env::args().any(|a| a == app::AGAIN);
    let mut tries = if again { 50 } else { 0 };
    while lock.try_lock().is_err() {
        if tries == 0 {
            if !again {
                window::call_running();
            }
            return Ok(());
        }
        tries -= 1;
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    config::adopt();
    app::run()
}
