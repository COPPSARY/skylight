//! Takes something out of the island and into another app.

use crate::i18n::tr;
use crate::sources::clips::What;
use crate::sources::parcel;
use crate::sources::shelf::Thing;
use crate::sources::{post, Event};
use skylight_mac::dragging;
use windows::Win32::Foundation::HWND;

/// Starts to drag it, with the button held down. `Event::Dropped` tells when
/// it is over. False if it cannot be.
pub fn start(window: HWND, what: &What) -> bool {
    let name = format!("{}.png", tr("Picture"));
    let carried = match what {
        What::Text(text) => dragging::What::Text(text, what.link()),
        What::Picture(png) => dragging::What::Picture(png, &name),
    };
    dragging::start(window, carried, || post(Event::Dropped))
}

/// The same for what is on the shelf.
pub fn start_things(window: HWND, things: Vec<Thing>) -> bool {
    let done = || post(Event::Dropped);
    if things.iter().any(|t| t.path().is_some()) {
        // Together with files, the rest are files as well.
        let Some(files) = parcel::files(&things) else { return false };
        return dragging::start_all(window, files.iter().map(|f| dragging::What::File(f)).collect(), done);
    }
    let all = things.iter().filter_map(|t| match t {
        Thing::Link { url, .. } => Some(dragging::What::Text(url, Some(url))),
        Thing::Text(text) => Some(dragging::What::Text(text, None)),
        Thing::File(_) => None,
    });
    dragging::start_all(window, all.collect(), done)
}
