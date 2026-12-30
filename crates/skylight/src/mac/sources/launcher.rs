//! The apps in the folders Launchpad looks in, and those of the system that
//! Spotlight also finds, such as Finder.

use super::App;
use crate::sources::apps;
use crate::sources::shelf::Thumb;
use std::path::{Path, PathBuf};

pub fn ready() {}

pub fn all() -> Vec<App> {
    let mut found = vec![];
    let own = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"));
    // Safari is on a volume of its own.
    let shared = ["/Applications", "/System/Applications", "/System/Cryptexes/App/System/Applications"].map(PathBuf::from);
    for folder in shared.into_iter().chain(own) {
        read(&folder, true, &mut found);
    }
    // The rest of CoreServices is parts of macOS that are not there to be opened.
    read(Path::new("/System/Library/CoreServices/Applications"), false, &mut found);
    // It only installs what is handed to it.
    found.retain(|a| !a.id.ends_with("/iOS App Installer.app"));
    found.push(app("/System/Library/CoreServices/Finder.app".into()));
    found
}

fn app(id: String) -> App {
    App { name: apps::called(&id), icon: id.clone(), id }
}

/// Also what is in a folder there, such as Utilities.
fn read(folder: &Path, deeper: bool, found: &mut Vec<App>) {
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().is_some_and(|e| e == "app") {
            found.push(app(path.to_string_lossy().into_owned()));
        } else if deeper && path.is_dir() {
            read(&path, false, found);
        }
    }
}

pub fn icon(what: &str, side: u32) -> Option<Thumb> {
    apps::face(what, side).icon.map(|art| (art.pixels.clone(), art.side))
}
