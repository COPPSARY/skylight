//! The apps that have a desktop entry.

use super::App;
use crate::sources::apps;
use crate::sources::shelf::Thumb;

pub fn ready() {}

pub fn all() -> Vec<App> {
    let shown = apps::installed().into_iter().filter(|e| !e.hidden && !e.program.is_empty());
    shown.map(|e| App { name: e.name, id: e.id, icon: e.icon }).collect()
}

pub fn icon(what: &str, side: u32) -> Option<Thumb> {
    apps::picture(what, side).map(|art| (art.pixels, art.side))
}
