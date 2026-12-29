//! Files, links and texts that were put down on the island for a moment. Files
//! stay where they are on the disk: only their paths are kept. All of it is in memory
//! only, and nothing here moves or deletes a file.

use super::clips::What;
use super::{favicon, picture, post, Event};
use std::path::{Path, PathBuf};

#[cfg_attr(windows, path = "../windows/sources/shelf.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/shelf.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/shelf.rs")]
pub mod os;

/// Older ones than the last this many are forgotten.
const MOST: usize = 60;

/// Longest text that is kept, in letters.
pub const LONG: usize = 100_000;

/// Something on the shelf.
#[derive(Clone, Debug, PartialEq)]
pub enum Thing {
    File(PathBuf),
    /// Always a whole address of the web.
    Link { url: String, title: String },
    Text(String),
}

impl Thing {
    /// None if it is not an address of the web.
    pub fn link(url: &str, title: &str) -> Option<Self> {
        let url = What::Text(url.into()).link()?.to_string();
        let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(200).collect();
        // Often it is only the address again.
        let title = if title.contains("://") { String::new() } else { title };
        Some(Self::Link { url, title })
    }

    pub fn path(&self) -> Option<&Path> {
        if let Self::File(path) = self { Some(path) } else { None }
    }

    /// What is written below it.
    pub fn name(&self) -> String {
        match self {
            Self::File(path) => path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
            Self::Link { url, title } if title.is_empty() => {
                let host = favicon::host(url).unwrap_or(url);
                host.strip_prefix("www.").unwrap_or(host).into()
            }
            Self::Link { title, .. } => title.clone(),
            Self::Text(text) => text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().chars().take(60).collect(),
        }
    }

    /// It as plain text.
    pub fn text(&self) -> String {
        match self {
            Self::File(path) => path.to_string_lossy().into_owned(),
            Self::Link { url, .. } => url.clone(),
            Self::Text(text) => text.clone(),
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::File(a), Self::File(b)) => same(a, b),
            (Self::Link { url: a, .. }, Self::Link { url: b, .. }) => a == b,
            _ => self == other,
        }
    }
}

/// A square picture: premultiplied BGRA, and its side.
pub type Thumb = (Vec<u8>, u32);

pub enum News {
    /// Files or a link are dragged somewhere on the screen.
    Near,
    /// They were let go, wherever that was.
    Over,
    /// They are above the island, or no longer.
    Above(bool),
    /// They were dropped on it.
    Dropped(Vec<Thing>),
    /// Files were copied, or cut.
    Copied(Vec<Thing>, bool),
    Thumb(u64, Option<Thumb>),
    /// A closer look at one of them was read.
    Peeked(Box<super::peek::Peeked>),
    /// Those of the ones looked for that are not there.
    Missing(Vec<u64>),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: u64,
    pub what: Thing,
    pub pinned: bool,
    /// Cut in another app, so it may well be somewhere else soon.
    pub leaving: bool,
    pub missing: bool,
    pub thumb: Option<Thumb>,
}

/// What is on the shelf, the newest first.
#[derive(Default)]
pub struct List {
    items: Vec<Item>,
    next: u64,
    /// What the user took off last, and where it was.
    off: Vec<(usize, Item)>,
}

fn same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b }
}

impl List {
    fn push(&mut self, what: Thing) {
        self.next += 1;
        self.items.push(Item { id: self.next, what, pinned: false, leaving: false, missing: false, thumb: None });
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn change(&mut self, id: u64, change: impl FnOnce(&mut Item)) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            change(item);
        }
    }

    pub fn pin(&mut self, id: u64) {
        self.change(id, |i| i.pinned ^= true);
    }

    /// Puts these at the front. One that is there already moves there.
    pub fn add(&mut self, things: Vec<Thing>, leaving: bool) {
        let mut new: Vec<Item> = vec![];
        for what in things {
            if new.iter().any(|i| i.what.same(&what)) {
                continue;
            }
            match self.items.iter().position(|i| i.what.same(&what)) {
                Some(at) => new.push(self.items.remove(at)),
                None => {
                    self.push(what);
                    new.extend(self.items.pop());
                }
            }
        }
        for item in &mut new {
            (item.leaving, item.missing) = (leaving, false);
        }
        self.items.splice(0..0, new);
        let mut left = MOST;
        self.items.retain(|i| {
            let stays = i.pinned || left > 0;
            left = left.saturating_sub(1);
            stays
        });
    }

    pub fn remove(&mut self, gone: impl Fn(&Item) -> bool) {
        self.items.retain(|i| !gone(i));
    }

    /// The user takes these off, which can be taken back.
    pub fn take_off(&mut self, gone: impl Fn(&Item) -> bool) {
        let off: Vec<(usize, Item)> = self.items.iter().enumerate().filter(|(_, i)| gone(i)).map(|(at, i)| (at, i.clone())).collect();
        if !off.is_empty() {
            self.off = off;
            self.remove(gone);
        }
    }

    /// How many can be put back.
    pub fn off(&self) -> usize {
        self.off.len()
    }

    /// Puts them back to where they were.
    pub fn put_back(&mut self) {
        for (at, item) in std::mem::take(&mut self.off) {
            // It may have come again by itself.
            if !self.items.iter().any(|i| i.what.same(&item.what)) {
                self.items.insert(at.min(self.items.len()), item);
            }
        }
    }

    /// They are gone for good.
    pub fn forget(&mut self) {
        self.off = vec![];
    }

    /// Some were looked for. What left on purpose goes, the rest is marked.
    pub fn missing(&mut self, ids: &[u64]) {
        for item in &mut self.items {
            item.missing = ids.contains(&item.id);
        }
        if self.items.iter().any(|i| i.missing && i.leaving) {
            self.remove(|i| i.missing && i.leaving);
        }
    }
}

/// Loads the pictures of these, one after another, and posts each. Those of
/// links come from their websites, on a thread of their own as that takes longer.
pub fn thumbs(all: Vec<(u64, Thing)>, side: u32, icons: bool) {
    let (mut files, mut links) = (vec![], vec![]);
    for (id, what) in all {
        match what {
            Thing::File(path) => files.push((id, path)),
            Thing::Link { url, .. } if icons => links.push((id, url)),
            _ => {}
        }
    }
    let tell = |id, thumb: Option<Thumb>| post(Event::Shelf(News::Thumb(id, thumb)));
    if !files.is_empty() {
        std::thread::spawn(move || {
            os::ready();
            files.into_iter().for_each(|(id, path)| tell(id, os::thumb(&path, side)));
        });
    }
    if !links.is_empty() {
        std::thread::spawn(move || {
            picture::prepare();
            for (id, url) in links {
                if let Some(icon) = favicon::of(&url) {
                    tell(id, Some(icon));
                }
            }
        });
    }
}

/// Looks which are still there. Not on the main thread, as a drive on the
/// network can take long.
pub fn look(items: &[Item]) {
    let all: Vec<(u64, PathBuf)> = items.iter().filter_map(|i| Some((i.id, i.what.path()?.to_path_buf()))).collect();
    if all.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let gone = all.into_iter().filter(|(_, path)| !path.exists()).map(|(id, _)| id).collect();
        post(Event::Shelf(News::Missing(gone)));
    });
}

/// Whether nothing can be seen through a picture.
pub fn solid(pixels: &mut [u8]) -> bool {
    // Pictures without a see-through part often leave that at zero.
    if pixels.iter().skip(3).step_by(4).all(|a| *a == 0) {
        pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    pixels.iter().skip(3).step_by(4).all(|a| *a == 255)
}

/// Makes a picture of any shape square. A photo is cut to its middle, and an
/// icon gets room around it.
fn square(mut pixels: Vec<u8>, (w, h): (u32, u32)) -> Option<Thumb> {
    if w == 0 || h == 0 || pixels.len() != (w * h * 4) as usize {
        return None;
    }
    let solid = solid(&mut pixels);
    if w == h {
        return Some((pixels, w));
    }
    let side = if solid { w.min(h) } else { w.max(h) };
    let mut out = vec![0; (side * side * 4) as usize];
    let (cols, rows) = (w.min(side), h.min(side));
    let from = ((w - cols) / 2, (h - rows) / 2);
    let to = ((side - cols) / 2, (side - rows) / 2);
    let long = (cols * 4) as usize;
    for y in 0..rows {
        let a = (((from.1 + y) * w + from.0) * 4) as usize;
        let b = (((to.1 + y) * side + to.0) * 4) as usize;
        out[b..b + long].copy_from_slice(&pixels[a..a + long]);
    }
    Some((out, side))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &List) -> Vec<String> {
        list.items().iter().map(|i| i.what.name()).collect()
    }

    fn files(paths: &[&str]) -> Vec<Thing> {
        paths.iter().map(|p| Thing::File(p.into())).collect()
    }

    #[test]
    fn what_was_taken_off_comes_back_to_its_place() {
        let mut list = List::default();
        list.add(files(&["a", "b", "c", "d"]), false);
        let before: Vec<u64> = list.items().iter().map(|i| i.id).collect();
        list.take_off(|i| i.id == before[1] || i.id == before[3]);
        assert_eq!((list.items().len(), list.off()), (2, 2));
        // Nothing more was taken off, so the last ones can still come back.
        list.take_off(|_| false);
        list.put_back();
        assert_eq!(list.items().iter().map(|i| i.id).collect::<Vec<_>>(), before);
        assert_eq!(list.off(), 0);
        // One that came again meanwhile is there only once.
        list.take_off(|_| true);
        list.add(files(&["c"]), false);
        list.put_back();
        assert_eq!(list.items().len(), 4);
    }

    #[test]
    fn the_newest_are_first_and_none_is_there_twice() {
        let mut list = List::default();
        list.add(files(&["/x/a", "/x/b", "/x/a"]), false);
        assert_eq!(names(&list), ["a", "b"]);
        let id = list.items()[1].id;
        list.add(files(&["/x/c", "/x/b"]), false);
        assert_eq!(names(&list), ["c", "b", "a"]);
        assert_eq!(list.items()[1].id, id);
    }

    #[test]
    fn too_many_are_forgotten_unless_pinned() {
        let mut list = List::default();
        list.add(files(&["/x/a", "/x/b"]), false);
        list.pin(list.items()[0].id);
        list.add((0..MOST * 2).map(|i| Thing::File(format!("/y/{i}").into())).collect(), false);
        assert_eq!(list.items().len(), MOST + 1);
        assert!(list.items().last().unwrap().pinned);
    }

    #[test]
    fn what_left_goes_and_what_is_gone_is_marked() {
        let mut list = List::default();
        list.add(files(&["/x/a"]), false);
        list.add(files(&["/x/b"]), true);
        let ids: Vec<u64> = list.items().iter().map(|i| i.id).collect();
        list.missing(&[]);
        assert_eq!(names(&list), ["b", "a"]);
        list.missing(&ids);
        assert_eq!(names(&list), ["a"]);
        assert!(list.items()[0].missing);
        list.missing(&[]);
        assert!(!list.items()[0].missing);
    }

    #[test]
    fn links_and_texts_have_a_name() {
        let name = |url, title| Thing::link(url, title).unwrap().name();
        assert_eq!(name("https://www.example.com/a", ""), "example.com");
        assert_eq!(name("https://example.com/a", "  A \n page "), "A page");
        assert_eq!(name("https://example.com/a", "https://example.com/a"), "example.com");
        assert_eq!(Thing::Text("\n  first line \nsecond".into()).name(), "first line");
        for odd in ["file:///c:/x", "javascript:alert(1)", "example.com", "https://a b", ""] {
            assert!(Thing::link(odd, "").is_none(), "{odd}");
        }
        let mut list = List::default();
        list.add(vec![Thing::link("https://a.com/", "A").unwrap(), Thing::link("https://a.com/", "B").unwrap()], false);
        assert_eq!(list.items().len(), 1);
    }

    #[test]
    fn a_photo_is_cut_and_an_icon_gets_room() {
        let solid = |w: u32, h: u32| (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect::<Vec<u8>>();
        let (cut, side) = square(solid(4, 2), (4, 2)).unwrap();
        assert_eq!((side, cut[0], cut[4], cut[8]), (2, 1, 2, 5));
        let mut icon = solid(2, 4);
        icon[3] = 0;
        let (padded, side) = square(icon, (2, 4)).unwrap();
        // The dot in the corner can be seen through, as can the room around.
        assert_eq!((side, padded[3], padded[4 + 3], padded[8 + 3]), (4, 0, 0, 255));
        // One that says nothing about being see-through is not.
        assert_eq!(square(vec![9, 9, 9, 0], (1, 1)).unwrap().0, [9, 9, 9, 255]);
        assert!(square(vec![], (0, 0)).is_none() && square(vec![0; 3], (1, 1)).is_none());
    }
}
