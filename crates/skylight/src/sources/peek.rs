//! What a closer look at something from the shelf shows. Only read once the
//! user asks for it, and never written anywhere.

use super::shelf::{os, solid, Thing, Thumb};
use super::{favicon, post, Event};
use crate::i18n::{fill, tr};
use std::io::Read;
use std::path::Path;

/// Bytes of a file that are read to show its text, and letters of it on show.
const READ: u64 = 64 << 10;
const LETTERS: usize = 12_000;
/// Names of a folder on show.
const NAMES: usize = 200;

pub enum Look {
    /// It is still being read.
    Loading,
    /// A picture in the middle of a square, and how large it is itself.
    Picture(Thumb, (u32, u32)),
    /// Only its icon, as there is nothing to see of it.
    Icon(Thumb),
    Text(String),
    /// A link has nothing more than what the shelf knows.
    Link,
    Nothing,
}

pub struct Peeked {
    /// Which one of the shelf it is.
    pub id: u64,
    pub look: Look,
    /// What kind of thing it is, and how large.
    pub about: String,
}

/// Reads what there is to see, on a thread of its own, and posts it. `room` is
/// the most pixels that a picture may be wide and high.
pub fn open(id: u64, what: Thing, room: (u32, u32)) {
    std::thread::spawn(move || {
        let (look, about) = match &what {
            Thing::Link { url, .. } => (Look::Link, favicon::host(url).unwrap_or_default().into()),
            Thing::Text(text) => (Look::Text(start(text)), fill(tr("{} letters"), &[("", &text.chars().count())])),
            Thing::File(path) => file(path, room),
        };
        post(Event::Shelf(super::shelf::News::Peeked(Box::new(Peeked { id, look, about }))));
    });
}

fn file(path: &Path, room: (u32, u32)) -> (Look, String) {
    let Ok(meta) = std::fs::metadata(path) else { return (Look::Nothing, String::new()) };
    if meta.is_dir() {
        let (names, count) = folder(path);
        return (Look::Text(names), crate::views::shelf::count(count));
    }
    let kind = path.extension().map(|e| e.to_string_lossy().to_uppercase()).filter(|e| e.len() <= 5);
    let about = kind.into_iter().chain([size(meta.len())]).collect::<Vec<_>>().join(" \u{b7} ");
    // Reading one that is only in the cloud would download it.
    if !os::away(&meta) {
        let mut bytes = vec![];
        let read = std::fs::File::open(path).and_then(|f| f.take(READ).read_to_end(&mut bytes));
        if let Some(text) = read.ok().and_then(|_| text(&bytes)) {
            return (Look::Text(start(&text)), about);
        }
    }
    os::ready();
    let look = match os::picture(path, room) {
        Some((pixels, size, true)) => framed(pixels, size).map(|p| Look::Picture(p, size)),
        Some((pixels, size, false)) => framed(pixels, size).map(Look::Icon),
        None => None,
    };
    (look.unwrap_or(Look::Nothing), about)
}

/// What is in a folder, one name on a line and folders first, and how many.
fn folder(path: &Path) -> (String, usize) {
    let mut all: Vec<(bool, String)> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (!e.file_type().is_ok_and(|t| t.is_dir()), e.file_name().to_string_lossy().into_owned()))
        .collect();
    all.sort_by_cached_key(|(file, name)| (*file, name.to_lowercase()));
    let count = all.len();
    let names = all.into_iter().take(NAMES).map(|(file, name)| if file { name } else { format!("{name}{}", std::path::MAIN_SEPARATOR) });
    (names.collect::<Vec<_>>().join("\n"), count)
}

fn size(bytes: u64) -> String {
    let (mut left, mut unit) = (bytes as f64, "B");
    for next in ["KB", "MB", "GB", "TB"] {
        if left < 1000.0 {
            break;
        }
        (left, unit) = (left / 1024.0, next);
    }
    if left < 9.95 && unit != "B" { format!("{left:.1} {unit}") } else { format!("{left:.0} {unit}") }
}

fn start(text: &str) -> String {
    text.chars().take(LETTERS).collect::<String>().replace('\t', "    ").trim_end().into()
}

/// The start of a file as text, if that is what it is.
fn text(bytes: &[u8]) -> Option<String> {
    let wide = |of: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].as_chunks::<2>().0.iter().map(|b| of(*b)).collect::<Vec<_>>());
    if bytes.starts_with(&[0xff, 0xfe]) {
        return Some(wide(u16::from_le_bytes));
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return Some(wide(u16::from_be_bytes));
    }
    // These are written in letters, but are not to be read by people.
    if bytes.is_empty() || bytes.starts_with(b"%PDF") || bytes.starts_with(b"{\\rtf") {
        return None;
    }
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        // The end of what was read may be within a letter.
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    let text = text.trim_start_matches('\u{feff}');
    let odd = text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}' | '\u{1b}'));
    (!odd).then(|| text.into())
}

/// Puts a picture into the middle of a square, with round corners if it fills
/// all of itself.
fn framed(mut pixels: Vec<u8>, (w, h): (u32, u32)) -> Option<Thumb> {
    if w == 0 || h == 0 || pixels.len() != (w * h * 4) as usize {
        return None;
    }
    if solid(&mut pixels) {
        round(&mut pixels, (w, h), (w.max(h) as f32 * 0.03).clamp(4.0, 20.0));
    }
    let side = w.max(h);
    let mut out = vec![0; (side * side * 4) as usize];
    let (left, top) = ((side - w) / 2, (side - h) / 2);
    let long = (w * 4) as usize;
    for y in 0..h {
        let (a, b) = ((y * w * 4) as usize, (((top + y) * side + left) * 4) as usize);
        out[b..b + long].copy_from_slice(&pixels[a..a + long]);
    }
    Some((out, side))
}

fn round(pixels: &mut [u8], (w, h): (u32, u32), radius: f32) {
    let radius = radius.min(w.min(h) as f32 / 2.0);
    // How far a dot is inside the corner next to it.
    let inside = |at: u32, long: u32| (radius - (at as f32 + 0.5).min(long as f32 - at as f32 - 0.5)).max(0.0);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (inside(x, w), inside(y, h));
            if dx > 0.0 && dy > 0.0 {
                let part = (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
                let at = ((y * w + x) * 4) as usize;
                pixels[at..at + 4].iter_mut().for_each(|v| *v = (f32::from(*v) * part) as u8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_people_can_read_is_text() {
        assert_eq!(text("a,b\r\n\u{e9}".as_bytes()).unwrap(), "a,b\r\n\u{e9}");
        assert_eq!(text(b"\xef\xbb\xbfhello").unwrap(), "hello");
        assert_eq!(text(b"\xff\xfeh\0i\0").unwrap(), "hi");
        // Cut within the last letter.
        assert_eq!(text(&"ab\u{e9}".as_bytes()[..3]).unwrap(), "ab");
        for other in [&b""[..], b"%PDF-1.7", b"{\\rtf1", b"MZ\0\x01", b"\x89PNG\r\n", b"a\x01b"] {
            assert!(text(other).is_none(), "{other:?}");
        }
        assert_eq!(start(&"x".repeat(LETTERS * 2)).len(), LETTERS);
    }

    #[test]
    fn sizes_are_short() {
        let all = [0, 999, 1024, 1536, 20 * 1024, 5 << 20, 3 << 30];
        assert_eq!(all.map(size), ["0 B", "999 B", "1.0 KB", "1.5 KB", "20 KB", "5.0 MB", "3.0 GB"]);
    }

    #[test]
    fn a_folder_lists_folders_first() {
        let root = std::env::temp_dir().join(format!("skylight-peek-{}", std::process::id()));
        std::fs::create_dir_all(root.join("z")).unwrap();
        std::fs::write(root.join("B.txt"), "words").unwrap();
        std::fs::write(root.join("a.txt"), "").unwrap();
        assert_eq!(folder(&root), (format!("z{}\na.txt\nB.txt", std::path::MAIN_SEPARATOR), 3));
        let (look, about) = file(&root.join("B.txt"), (10, 10));
        assert!(matches!(look, Look::Text(t) if t == "words") && about == "TXT \u{b7} 5 B");
        assert!(matches!(file(&root.join("none"), (10, 10)).0, Look::Nothing));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_picture_sits_in_a_square_with_round_corners() {
        let (pixels, side) = framed(vec![255; 40 * 20 * 4], (40, 20)).unwrap();
        let alpha = |x: usize, y: usize| pixels[(y * 40 + x) * 4 + 3];
        assert_eq!(side, 40);
        // Above it is nothing, its corner is cut, and its middle is whole.
        assert_eq!((alpha(20, 5), alpha(0, 10), alpha(20, 20), alpha(20, 10)), (0, 0, 255, 255));
        assert!(framed(vec![], (0, 0)).is_none());
    }
}
