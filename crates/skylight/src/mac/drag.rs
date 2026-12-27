//! Takes something out of the island and into another app.

use crate::i18n::tr;
use crate::sources::clips::What;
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
