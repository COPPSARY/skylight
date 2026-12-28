//! Reading and choosing the user's picture, with Image I/O and an open panel.

use crate::i18n::tr;
use super::Pixels;
use skylight_mac::{cf, host};
use std::path::PathBuf;
use std::sync::mpsc::channel;
use windows::core::{Error, Result};

/// Nothing to set up on the thread.
pub(super) fn ready(_dialog: bool) {}

/// No side of the result is longer than `side`.
pub(super) fn decode(bytes: &[u8], side: u32) -> Result<Pixels> {
    let image = cf::load_image(bytes, side);
    if image.is_null() {
        return Err(Error::new("not a picture"));
    }
    let (w, h) = unsafe { (cf::CGImageGetWidth(image) as u32, cf::CGImageGetHeight(image) as u32) };
    let pixels = cf::draw_pixels(w, h, |c| unsafe {
        cf::CGContextDrawImage(c, cf::rect(0.0, 0.0, w as f64, h as f64), image);
    });
    unsafe { cf::CGImageRelease(image) };
    Ok((pixels, (w, h)))
}

/// Shows the open panel, and waits for the file chosen there.
pub(super) fn ask(theme: bool) -> Result<PathBuf> {
    const KINDS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "heic", "avif"];
    let (send, chosen) = channel();
    let (title, kinds): (_, &'static [&'static str]) =
        if theme { (tr("Choose a theme"), &["skytheme"]) } else { (tr("Choose a picture"), KINDS) };
    host::choose_file(title, kinds, Box::new(move |file| {
        let _ = send.send(file);
    }));
    chosen.recv().ok().flatten().ok_or_else(|| Error::new("nothing chosen"))
}

/// The same for a folder.
pub(super) fn ask_folder() -> Result<PathBuf> {
    let (send, chosen) = channel();
    host::choose_folder(tr("Choose a folder"), Box::new(move |folder| {
        let _ = send.send(folder);
    }));
    chosen.recv().ok().flatten().ok_or_else(|| Error::new("nothing chosen"))
}
