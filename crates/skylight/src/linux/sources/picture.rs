//! Pictures through the `image` crate, and the file dialog of the desktop.

use crate::i18n::tr;
use super::Pixels;
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use windows::core::{Error, Result};

/// Nothing to prepare here.
pub(super) fn ready(_: bool) {}

pub(super) fn ask(theme: bool) -> Result<PathBuf> {
    let kinds = if theme { "*.skytheme" } else { "*.png *.jpg *.jpeg *.webp *.bmp *.gif *.ico" };
    let pick_title = if theme { tr("Choose a theme") } else { tr("Choose a picture") };
    let pictures = if theme { tr("Themes") } else { tr("Pictures") };
    let mut zenity = Command::new("zenity");
    let z_title = format!("--title={pick_title}");
    let z_filter = format!("--file-filter={pictures} | {kinds}");
    zenity.args(["--file-selection", &z_title, &z_filter]);
    let mut other = Command::new("kdialog");
    let k_filter = format!("{kinds}|{pictures}");
    other.args(["--title", pick_title, "--getopenfilename", ".", &k_filter]);
    chosen(zenity, other)
}

pub(super) fn ask_folder() -> Result<PathBuf> {
    let title = tr("Choose a folder");
    let mut zenity = Command::new("zenity");
    zenity.args(["--file-selection", "--directory", &format!("--title={title}")]);
    let mut other = Command::new("kdialog");
    other.args(["--title", title, "--getexistingdirectory", "."]);
    chosen(zenity, other)
}

/// Shows one of them, and waits for what is chosen there.
fn chosen(mut zenity: Command, mut other: Command) -> Result<PathBuf> {
    // Whichever of them the desktop comes with.
    let (first, then) = if crate::kde::session() { (&mut other, &mut zenity) } else { (&mut zenity, &mut other) };
    let done = first.output().or_else(|_| then.output())?;
    let path = String::from_utf8_lossy(&done.stdout).trim_end_matches('\n').to_string();
    if done.status.success() && !path.is_empty() { Ok(path.into()) } else { Err(Error::new("nothing was chosen")) }
}

/// No side of the result is longer than `side`.
pub(super) fn decode(bytes: &[u8], side: u32) -> Result<Pixels> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    // Phones save photos lying on their side, with a note to turn them.
    let turn = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    if image.width().max(image.height()) > side {
        image = image.resize(side, side, image::imageops::FilterType::Triangle);
    }
    image.apply_orientation(turn);
    let image = image.into_rgba8();
    let size = image.dimensions();
    let mut pixels = image.into_raw();
    for p in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = p.map(u16::from);
        let part = |v: u16| (v * a / 255) as u8;
        *p = [part(b), part(g), part(r), a as u8];
    }
    Ok((pixels, size))
}
