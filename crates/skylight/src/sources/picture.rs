//! The picture in the background: the user's own, or the one of a theme.

use super::{post, Event};
use crate::config::Config;
use crate::i18n::{fill, tr};
use crate::theme::{Art, Kit};
use std::path::{Path, PathBuf};

#[cfg_attr(windows, path = "../windows/sources/picture.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/picture.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/picture.rs")]
mod os;
use os::{ask, decode};

/// Longest side in pixels. The island is never larger on a normal display.
const SIDE: u32 = 1100;
/// Larger files are not read.
const HEAVY: u64 = 40 * 1024 * 1024;

/// Premultiplied BGRA, and its size.
pub type Pixels = (Vec<u8>, (u32, u32));

pub struct Picture {
    pub art: Art,
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
    /// The user just chose it, for the theme with this slot.
    pub chosen: Option<usize>,
}

/// The file that comes with a theme.
pub fn packed(kit: Kit) -> &'static [u8] {
    match kit {
        Kit::Edgerunners => include_bytes!("../../assets/themes/edgerunners.jpg"),
        Kit::Spider => include_bytes!("../../assets/themes/spider.jpg"),
        Kit::Hunter => include_bytes!("../../assets/themes/hunter.jpg"),
    }
}

fn load(art: &Art) -> Result<Pixels, String> {
    let broken = |_| tr("This picture could not be opened").to_string();
    match art {
        Art::Own(kit) => decode(packed(*kit), SIDE).map_err(broken),
        Art::File(path) => {
            if std::fs::metadata(path).is_ok_and(|m| m.len() > HEAVY) {
                return Err(tr("This picture is larger than 40 MB").into());
            }
            let bytes = std::fs::read(path).map_err(|_| tr("This picture could not be opened").to_string())?;
            decode(&bytes, SIDE).map_err(broken)
        }
    }
}

/// Reads a picture in the background and posts it.
pub fn open(art: Art) {
    std::thread::spawn(move || {
        os::ready(false);
        let done = load(&art).map(|(pixels, size)| Box::new(Picture { art, pixels, size, chosen: None }));
        post(Event::Picture(done));
    });
}

/// Lets the user choose a file for the theme with this slot, keeps a copy and
/// posts it. Not choosing anything posts nothing.
pub fn choose(slot: usize) {
    std::thread::spawn(move || {
        os::ready(true);
        let Ok(file) = ask(false) else { return };
        // Reads it first, so a broken file never replaces a good one.
        let done = load(&Art::File(file.to_string_lossy().into_owned())).and_then(|(pixels, size)| {
            let art = Art::File(keep(&file, slot)?);
            Ok(Box::new(Picture { art, pixels, size, chosen: Some(slot) }))
        });
        post(Event::Picture(done));
    });
}

/// Pixels on a side of the icon on the bar.
const ICON: u32 = 64;

/// Reads the icon for the bar in the background and posts it.
pub fn open_icon(path: String) {
    std::thread::spawn(move || {
        os::ready(false);
        post(Event::Icon(load_icon(Path::new(&path))));
    });
}

/// Lets the user choose an icon, keeps a copy and posts where it is.
pub fn choose_icon() {
    std::thread::spawn(move || {
        os::ready(true);
        let Ok(file) = ask(false) else { return };
        let kept = match load_icon(&file) {
            Some(_) => keep_in(&icons(), &file),
            None => Err(tr("This picture could not be opened").into()),
        };
        post(Event::IconChosen(kept));
    });
}

/// Lets the user choose a background image for a custom theme, validates it
/// through the existing decoder, copies it into `custom-themes/images/`, and
/// posts the bare managed filename.
pub fn choose_custom_image(store_dir: PathBuf) {
    std::thread::spawn(move || {
        os::ready(true);
        let Ok(file) = ask(false) else { return };
        let done = load(&Art::File(file.to_string_lossy().into_owned())).and_then(|_| {
            let store = crate::custom::CustomStore::load_from(store_dir);
            store.import_image(&file)
        });
        post(Event::CustomImage(done));
    });
}

/// Lets the user choose where the files of a phone go, and posts it.
pub fn choose_folder() {
    std::thread::spawn(move || {
        os::ready(true);
        if let Ok(folder) = os::ask_folder() {
            post(Event::PhoneFolder(folder));
        }
    });
}

/// Lets the user choose a shared theme, and reads it in the background.
pub fn choose_custom_theme(store_dir: PathBuf) {
    std::thread::spawn(move || {
        os::ready(true);
        let Ok(file) = os::ask(true) else { return };
        post(Event::CustomImported(crate::custom::CustomStore::load_from(store_dir).read_shared(&file)));
    });
}

/// Decodes a custom theme's image into a square BGRA buffer with aspect-preserving
/// cover framing, zoom, and pan applied for the requested viewport `tall` (h/w).
pub fn custom_sample(path: &Path, spot: crate::theme::Spot) -> Option<(Vec<u8>, u32)> {
    custom_source(path).map(|(src, size)| custom_crop(&src, size, spot))
}

/// The picture of a custom theme, small enough to crop again and again.
pub fn custom_source(path: &Path) -> Option<(Vec<u8>, (u32, u32))> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > HEAVY) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let (src, (sw, sh)) = decode(&bytes, 640).ok()?;
    (sw > 0 && sh > 0).then_some((src, (sw, sh)))
}

pub fn custom_crop(src: &[u8], (sw, sh): (u32, u32), spot: crate::theme::Spot) -> (Vec<u8>, u32) {
    let out_side = 240u32;
    let zoom = (spot.zoom.clamp(100, 400) as f32) / 100.0;
    let src_aspect = sw as f32 / sh as f32;
    // Cover-fit the image into the square buffer, then apply zoom.
    let (fit_w, fit_h) = if src_aspect >= 1.0 {
        (sw as f32 / src_aspect, sh as f32)
    } else {
        (sw as f32, sh as f32 * src_aspect)
    };
    let crop_w = (fit_w / zoom).clamp(1.0, sw as f32);
    let crop_h = (fit_h / zoom).clamp(1.0, sh as f32);
    let max_x = (sw as f32 - crop_w).max(0.0);
    let max_y = (sh as f32 - crop_h).max(0.0);
    let start_x = max_x * (spot.across.min(100) as f32 / 100.0);
    let start_y = max_y * (spot.down.min(100) as f32 / 100.0);

    let mut out = vec![0u8; (out_side * out_side * 4) as usize];
    for oy in 0..out_side {
        let sy = (start_y + (oy as f32 + 0.5) / out_side as f32 * crop_h)
            .clamp(0.0, (sh - 1) as f32) as usize;
        for ox in 0..out_side {
            let sx = (start_x + (ox as f32 + 0.5) / out_side as f32 * crop_w)
                .clamp(0.0, (sw - 1) as f32) as usize;
            let si = (sy * sw as usize + sx) * 4;
            let di = (oy as usize * out_side as usize + ox as usize) * 4;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    (out, out_side)
}

/// Windows reads pictures only on a thread that was prepared for it.
pub fn prepare() {
    os::ready(false);
}

/// All of a picture, in its full size.
#[cfg(windows)]
pub fn whole(bytes: &[u8]) -> Option<Pixels> {
    decode(bytes, u32::MAX).ok()
}

/// The picture in a file, no larger than `room`. None if it is something else.
#[cfg(not(windows))]
pub fn fitted(path: &Path, room: (u32, u32)) -> Option<Pixels> {
    const KINDS: [&str; 11] = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "ico", "tif", "tiff", "heic", "avif"];
    let end = path.extension()?.to_string_lossy().to_lowercase();
    if !KINDS.contains(&&end[..]) || std::fs::metadata(path).ok()?.len() > HEAVY {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let seen = decode(&bytes, room.0.max(room.1)).ok()?;
    let (w, h) = seen.1;
    // Only the longest side can be asked for.
    let by = (room.0 as f32 / w as f32).min(room.1 as f32 / h as f32);
    if by >= 1.0 { Some(seen) } else { decode(&bytes, ((w.max(h) as f32 * by) as u32).max(1)).ok() }
}

/// The square in the middle of something copied, small enough for a list.
pub fn thumb(bytes: &[u8]) -> Option<(Vec<u8>, u32)> {
    shrink(bytes, 64)
}

/// Deletes the copy of an icon that is not used any more.
pub fn forget_icon(path: &str) {
    if Path::new(path).parent() == Some(&icons()) {
        let _ = std::fs::remove_file(path);
    }
}

fn icons() -> PathBuf {
    Config::path().with_file_name("icon")
}

fn load_icon(path: &Path) -> Option<(Vec<u8>, u32)> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > HEAVY) {
        return None;
    }
    shrink(&std::fs::read(path).ok()?, ICON)
}

/// The logo of a plugin. Nobody agreed to anything yet when it is read, so only
/// a PNG that cannot take much time or memory is.
pub fn logo(path: &Path) -> Option<(Vec<u8>, u32)> {
    if std::fs::metadata(path).ok()?.len() > 1024 * 1024 {
        return None;
    }
    logo_in(&std::fs::read(path).ok()?)
}

pub fn logo_in(bytes: &[u8]) -> Option<(Vec<u8>, u32)> {
    const SIDE: u32 = 128;
    let (w, h) = png(bytes)?;
    ((1..=1024).contains(&w) && (1..=1024).contains(&h) && w.max(h) <= w.min(h) * 4).then(|| shrink(bytes, SIDE))?
}

/// The size of a PNG, from its start.
pub fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    let size = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;
    let number = |at: usize| Some(u32::from_be_bytes(size.get(at..at + 4)?.try_into().ok()?));
    Some((number(0)?, number(4)?))
}

/// The square in the middle, about `side` pixels wide.
fn shrink(bytes: &[u8], side: u32) -> Option<(Vec<u8>, u32)> {
    let (mut pixels, mut size) = decode(bytes, side).ok()?;
    let (long, short) = (size.0.max(size.1), size.0.min(size.1).max(1));
    if long > short {
        // Read larger, so that the short side still has enough to show.
        (pixels, size) = decode(bytes, (side * long / short).min(side * 16)).ok()?;
    }
    Some(crop(&pixels, size))
}

/// The square in the middle of a picture.
fn crop(pixels: &[u8], (w, h): (u32, u32)) -> (Vec<u8>, u32) {
    let side = w.min(h);
    let (left, top) = ((w - side) / 2, (h - side) / 2);
    let rows = pixels.chunks_exact((w * 4).max(4) as usize).skip(top as usize).take(side as usize);
    (rows.flat_map(|row| &row[(left * 4) as usize..((left + side) * 4) as usize]).copied().collect(), side)
}

/// Where copies of pictures are, by slot. Files with the same name must not
/// replace each other's.
fn folder(slot: usize) -> PathBuf {
    let all = Config::path().with_file_name("backgrounds");
    if slot == crate::theme::LENT {
        return all.join("custom");
    }
    match Kit::ALL.get(slot.wrapping_sub(1)) {
        Some(Kit::Edgerunners) => all.join("edgerunners"),
        Some(Kit::Spider) => all.join("spider"),
        Some(Kit::Hunter) => all.join("hunter"),
        None => all,
    }
}

/// Copies the file beside the settings, so moving the original changes nothing.
fn keep(file: &Path, slot: usize) -> Result<String, String> {
    keep_in(&folder(slot), file)
}

fn keep_in(folder: &Path, file: &Path) -> Result<String, String> {
    let copy = || -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(folder)?;
        let to = folder.join(file.file_name().unwrap_or_default());
        if to != file {
            std::fs::copy(file, &to)?;
        }
        Ok(to)
    };
    copy().map(|p| p.to_string_lossy().into_owned()).map_err(|e| fill(tr("The picture was not saved: {e}"), &[("e", &e)]))
}

/// Deletes the copy of a picture that is not used any more.
pub fn forget(path: &str, slot: usize) {
    if Path::new(path).parent() == Some(&folder(slot)) {
        let _ = std::fs::remove_file(path);
    }
}

/// A square piece of the picture of a theme, to show the theme with: its pixels
/// and how many are on each side. `side` is how many it needs at least, if the
/// picture has them.
pub fn sample(kit: Kit, side: u32) -> Option<(Vec<u8>, u32)> {
    // From the left and from the top, in percent of what is left over.
    let at = match kit {
        Kit::Edgerunners => (30, 40),
        Kit::Spider => (52, 0),
        Kit::Hunter => (55, 0),
    };
    let (pixels, size) = decode(packed(kit), side * 2).ok()?;
    Some(square(&pixels, size, at))
}

fn square(pixels: &[u8], (w, h): (u32, u32), at: (u32, u32)) -> (Vec<u8>, u32) {
    let side = w.min(h);
    let (x, y) = ((w - side) * at.0 / 100, (h - side) * at.1 / 100);
    let row = |y: u32| ((y * w + x) * 4) as usize;
    ((y..y + side).flat_map(|y| &pixels[row(y)..row(y) + side as usize * 4]).copied().collect(), side)
}

/// A piece of sky to show the other themes on, so glass can be told from colour.
pub fn sky(side: u32) -> Option<(Vec<u8>, u32)> {
    let (pixels, size) = decode(include_bytes!("../../assets/sky.jpg"), side * 2).ok()?;
    Some(square(&pixels, size, (50, 50)))
}

/// Leaves only a box in the middle of a square piece, `tall` high and with
/// corners of radius `round`, both in parts of its width.
pub fn cut((mut pixels, side): (Vec<u8>, u32), tall: f32, round: f32) -> (Vec<u8>, u32) {
    for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let from_middle = |v: usize| ((v as f32 + 0.5) / side as f32 - 0.5).abs();
        let x = from_middle(i % side as usize) - 0.5 + round;
        let y = from_middle(i / side as usize) - tall / 2.0 + round;
        let out = x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - round;
        let seen = (0.5 - out * side as f32).clamp(0.0, 1.0);
        *p = p.map(|v| (v as f32 * seen) as u8);
    }
    (pixels, side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_is_cut_to_a_box_with_round_corners() {
        os::ready(false);
        let (pixels, side) = cut(sky(300).unwrap(), 0.7, 0.1);
        assert_eq!(pixels.len(), (side * side * 4) as usize);
        let at = |v: f32| (v * side as f32) as usize;
        let seen = |x: f32, y: f32| pixels[(at(y) * side as usize + at(x)) * 4 + 3];
        assert_eq!([seen(0.5, 0.5), seen(0.01, 0.5), seen(0.5, 0.17), seen(0.5, 0.83)], [255; 4]);
        assert_eq!([seen(0.5, 0.1), seen(0.5, 0.9), seen(0.01, 0.16), seen(0.99, 0.84)], [0; 4]);
    }

    #[test]
    fn reads_the_app_icon_and_refuses_text() {
        os::ready(false);
        let load = |name: &str| load(&Art::File(format!("{}/{name}", env!("CARGO_MANIFEST_DIR"))));
        let (pixels, size) = load("assets/app.ico").unwrap();
        assert!(size.0 > 0 && pixels.len() == (size.0 * size.1 * 4) as usize);
        assert!(load("Cargo.toml").is_err());
        assert!(load("nowhere.png").is_err());
    }

    #[test]
    fn a_logo_is_a_png_of_a_sensible_size() {
        os::ready(false);
        let asset = |name: &str| format!("{}/{name}", env!("CARGO_MANIFEST_DIR"));
        let (pixels, side) = logo(Path::new(&asset("../../examples/plugins/hello/logo.png"))).unwrap();
        assert!(side > 0 && side <= 128 && pixels.len() == (side * side * 4) as usize);
        for other in ["assets/app.ico", "assets/themes/spider.jpg", "Cargo.toml", "nowhere.png"] {
            assert!(logo(Path::new(&asset(other))).is_none(), "{other}");
        }
        assert_eq!(png(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\0\0\0\0\x40\x08"), Some((256, 64)));
        assert_eq!(png(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0"), None);
    }

    #[test]
    fn every_theme_has_its_picture_with_it() {
        os::ready(false);
        for kit in Kit::ALL {
            let (pixels, (w, h)) = load(&Art::Own(kit)).unwrap();
            assert!(w.max(h) <= SIDE && w.min(h) > 300 && pixels.len() == (w * h * 4) as usize);
            assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            let (pixels, side) = sample(kit, 210).unwrap();
            assert!(side > 200 && pixels.len() == (side * side * 4) as usize);
        }
    }

    #[test]
    fn a_square_is_cut_where_it_was_asked_for() {
        let wide: Vec<u8> = (0..8).flat_map(|n| [n; 4]).collect();
        let firsts = |(pixels, side): (Vec<u8>, u32)| (pixels.iter().step_by(4).copied().collect::<Vec<_>>(), side);
        assert_eq!(firsts(square(&wide, (4, 2), (0, 0))), (vec![0, 1, 4, 5], 2));
        assert_eq!(firsts(square(&wide, (4, 2), (100, 50))), (vec![2, 3, 6, 7], 2));
        assert_eq!(firsts(square(&wide, (2, 4), (0, 50))), (vec![2, 3, 4, 5], 2));
    }

    #[test]
    fn an_icon_is_the_square_in_the_middle() {
        let wide = [1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3];
        assert_eq!(crop(&wide, (3, 1)), (vec![2, 2, 2, 2], 1));
        assert_eq!(crop(&wide, (1, 3)), (vec![2, 2, 2, 2], 1));
    }

    #[test]
    fn copies_for_two_themes_never_meet() {
        let all: Vec<PathBuf> = (0..crate::theme::SLOTS).map(folder).collect();
        assert!(all.iter().enumerate().all(|(i, f)| !all[..i].contains(f)));
    }
}
