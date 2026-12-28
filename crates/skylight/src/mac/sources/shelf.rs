//! Pictures of files: what is in them, or the icon that Finder shows.

use super::{square, Thumb};
use crate::sources::{apps, picture};
use std::path::Path;

pub fn ready() {}

/// Whether a file is only in the cloud.
pub fn away(meta: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & DATALESS != 0
}

/// Reading one that is only in the cloud would download it.
fn seen(path: &Path, room: (u32, u32)) -> Option<picture::Pixels> {
    let here = std::fs::metadata(path).is_ok_and(|m| !away(&m));
    here.then(|| picture::fitted(path, room)).flatten()
}

/// A preview of the file, or its icon.
pub fn thumb(path: &Path, side: u32) -> Option<Thumb> {
    // Twice as large, as only the middle of a wide one stays.
    let seen = seen(path, (side * 2, side * 2)).and_then(|(pixels, size)| square(pixels, size));
    seen.or_else(|| icon(path, side))
}

/// A preview that fits into `room`, or else its icon, and which of them it is.
pub fn picture(path: &Path, room: (u32, u32)) -> Option<(Vec<u8>, (u32, u32), bool)> {
    let seen = seen(path, room).map(|(pixels, size)| (pixels, size, true));
    seen.or_else(|| icon(path, 256).map(|(pixels, side)| (pixels, (side, side), false)))
}

fn icon(path: &Path, side: u32) -> Option<Thumb> {
    apps::face(path.to_str()?, side).icon.map(|art| (art.pixels.clone(), art.side))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_shows_itself_and_other_files_have_an_icon() {
        let logo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/hello/logo.png");
        let (pixels, side) = thumb(&logo, 48).unwrap();
        assert!(side <= 96 && pixels.len() == (side * side * 4) as usize);
        let (_, (w, h), seen) = picture(&logo, (40, 20)).unwrap();
        assert!(seen && w <= 40 && h <= 20);
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(picture(Path::new("/etc/hosts"), (400, 200)));
        });
        match told.recv_timeout(std::time::Duration::from_secs(30)) {
            Ok(icon) => {
                let (pixels, (w, h), seen) = icon.unwrap();
                assert!(!seen && pixels.len() == (w * h * 4) as usize && pixels.iter().any(|b| *b != 0));
            }
            // The system asks a service of its own for icons. On the Intel
            // machines of GitHub that one never answers. See the launcher.
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => eprintln!("no answer when asked for an icon"),
            Err(e) => panic!("no icon: {e}"),
        }
    }
}
