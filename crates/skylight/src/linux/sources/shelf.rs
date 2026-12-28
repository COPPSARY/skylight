//! Pictures of files: what is in them, or the icon that the theme has.

use super::{square, Thumb};
use crate::sources::{apps, picture};
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

pub fn ready() {}

/// Only Windows says so of a file.
pub fn away(_: &std::fs::Metadata) -> bool {
    false
}

/// A preview of the file, or its icon.
pub fn thumb(path: &Path, side: u32) -> Option<Thumb> {
    // Twice as large, as only the middle of a wide one stays.
    let seen = picture::fitted(path, (side * 2, side * 2)).and_then(|(pixels, size)| square(pixels, size));
    seen.or_else(|| icon(path, side))
}

/// A preview that fits into `room`, or else its icon, and which of them it is.
pub fn picture(path: &Path, room: (u32, u32)) -> Option<(Vec<u8>, (u32, u32), bool)> {
    let seen = picture::fitted(path, room).map(|(pixels, size)| (pixels, size, true));
    seen.or_else(|| icon(path, 256).map(|(pixels, side)| (pixels, (side, side), false)))
}

fn icon(path: &Path, side: u32) -> Option<Thumb> {
    let art = if path.is_dir() {
        apps::themed_picture("folder", "places", side)
    } else {
        icons(&path.file_name()?.to_string_lossy()).iter().find_map(|name| apps::themed_picture(name, "mimetypes", side))
    };
    art.map(|a| (a.pixels, a.side))
}

/// What the system knows of kinds of files: the kind by the end of a name, and
/// icons that stand for several kinds.
#[derive(Default)]
struct Kinds {
    ends: HashMap<String, String>,
    icons: HashMap<String, String>,
}

impl Kinds {
    fn read(globs: &str, icons: &str) -> Self {
        let mut all = Self::default();
        for line in globs.lines().filter(|l| !l.starts_with('#')) {
            let mut parts = line.splitn(4, ':').skip(1);
            let (Some(kind), Some(end)) = (parts.next(), parts.next().and_then(|g| g.strip_prefix("*."))) else { continue };
            // The first ones weigh most.
            all.ends.entry(end.to_lowercase()).or_insert_with(|| kind.into());
        }
        all.icons.extend(icons.lines().filter_map(|l| l.split_once(':')).map(|(kind, icon)| (kind.into(), icon.trim().into())));
        all
    }

    /// Names of icons for a file, the best one first.
    fn of(&self, name: &str) -> Vec<String> {
        let name = name.to_lowercase();
        // "a.tar.gz" is that before it is a "gz".
        let mut ends = name.match_indices('.').map(|(at, _)| &name[at + 1..]);
        let kind = ends.find_map(|end| self.ends.get(end));
        let mut all = vec![];
        if let Some(kind) = kind {
            all.push(kind.replace('/', "-"));
            all.extend(self.icons.get(kind).cloned());
            all.extend(kind.split('/').next().map(|major| format!("{major}-x-generic")));
        }
        all.push("text-x-generic".into());
        all
    }
}

fn icons(name: &str) -> Vec<String> {
    static KINDS: OnceLock<Kinds> = OnceLock::new();
    let read = |file: &str| std::fs::read_to_string(Path::new("/usr/share/mime").join(file)).unwrap_or_default();
    KINDS.get_or_init(|| Kinds::read(&read("globs2"), &read("generic-icons"))).of(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_the_icon_of_its_kind() {
        let kinds = Kinds::read(
            "# made\n60:application/x-compressed-tar:*.tar.gz\n50:application/gzip:*.gz\n50:application/pdf:*.pdf\n40:other/x:*.pdf\n50:text/x-make:makefile\n",
            "application/pdf:x-office-document\n",
        );
        assert_eq!(kinds.of("a.b.TAR.GZ")[0], "application-x-compressed-tar");
        assert_eq!(kinds.of("a.gz")[0], "application-gzip");
        assert_eq!(kinds.of("a.pdf"), ["application-pdf", "x-office-document", "application-x-generic", "text-x-generic"]);
        assert_eq!(kinds.of("nothing"), ["text-x-generic"]);
    }

    #[test]
    fn a_picture_shows_itself() {
        let logo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/hello/logo.png");
        let (pixels, side) = thumb(&logo, 48).unwrap();
        assert!(side <= 96 && pixels.len() == (side * side * 4) as usize && pixels.iter().any(|b| *b != 0));
        let (_, (w, h), seen) = picture(&logo, (40, 20)).unwrap();
        assert!(seen && w <= 40 && h <= 20 && w.max(h) >= 19);
    }
}
