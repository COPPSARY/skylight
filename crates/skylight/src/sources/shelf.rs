//! Files that were put down on the island for a moment. They stay where they
//! are on the disk: only their paths are kept, in memory, and nothing here
//! moves or deletes them.

use super::{post, Event};
use std::path::{Path, PathBuf};

#[cfg(windows)]
#[path = "../windows/sources/shelf.rs"]
mod os;
#[cfg(not(windows))]
mod os {
    pub fn ready() {}
    pub fn thumb(_: &std::path::Path, _: u32) -> Option<super::Thumb> {
        None
    }
}

/// Older ones than the last this many are forgotten.
const MOST: usize = 60;

/// A square picture: premultiplied BGRA, and its side.
pub type Thumb = (Vec<u8>, u32);

#[cfg_attr(not(windows), allow(dead_code))]
pub enum News {
    /// Files are dragged somewhere on the screen.
    Near,
    /// They were let go, wherever that was.
    Over,
    /// They are above the island, or no longer.
    Above(bool),
    /// They were dropped on it.
    Dropped(Vec<PathBuf>),
    /// Files were copied, or cut.
    Copied(Vec<PathBuf>, bool),
    Thumb(u64, Option<Thumb>),
    /// Those of the ones looked for that are not there.
    Missing(Vec<u64>),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: u64,
    pub path: PathBuf,
    pub pinned: bool,
    /// Cut in another app, so it may well be somewhere else soon.
    pub leaving: bool,
    pub missing: bool,
    pub thumb: Option<Thumb>,
}

impl Item {
    pub fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.to_string_lossy().into_owned()
    }
}

/// What is on the shelf, the newest first.
#[derive(Default)]
pub struct List {
    items: Vec<Item>,
    next: u64,
}

fn same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b }
}

impl List {
    fn push(&mut self, path: PathBuf) {
        self.next += 1;
        self.items.push(Item { id: self.next, path, pinned: false, leaving: false, missing: false, thumb: None });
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
    pub fn add(&mut self, paths: Vec<PathBuf>, leaving: bool) {
        let mut new: Vec<Item> = vec![];
        for path in paths {
            if new.iter().any(|i| same(&i.path, &path)) {
                continue;
            }
            match self.items.iter().position(|i| same(&i.path, &path)) {
                Some(at) => new.push(self.items.remove(at)),
                None => {
                    self.push(path);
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

/// Loads the pictures of these, one after another, and posts each.
pub fn thumbs(all: Vec<(u64, PathBuf)>, side: u32) {
    if all.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        os::ready();
        for (id, path) in all {
            post(Event::Shelf(News::Thumb(id, os::thumb(&path, side))));
        }
    });
}

/// Looks which are still there. Not on the main thread, as a drive on the
/// network can take long.
pub fn look(items: &[Item]) {
    let all: Vec<(u64, PathBuf)> = items.iter().map(|i| (i.id, i.path.clone())).collect();
    if all.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let gone = all.into_iter().filter(|(_, path)| !path.exists()).map(|(id, _)| id).collect();
        post(Event::Shelf(News::Missing(gone)));
    });
}

/// Makes a picture of any shape square. A photo is cut to its middle, and an
/// icon gets room around it.
#[cfg_attr(not(windows), allow(dead_code))]
fn square(mut pixels: Vec<u8>, (w, h): (u32, u32)) -> Option<Thumb> {
    if w == 0 || h == 0 || pixels.len() != (w * h * 4) as usize {
        return None;
    }
    // Pictures without a see-through part often leave that at zero.
    if pixels.iter().skip(3).step_by(4).all(|a| *a == 0) {
        pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    if w == h {
        return Some((pixels, w));
    }
    let solid = pixels.iter().skip(3).step_by(4).all(|a| *a == 255);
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
        list.items().iter().map(Item::name).collect()
    }

    #[test]
    fn the_newest_are_first_and_none_is_there_twice() {
        let mut list = List::default();
        list.add(vec!["/x/a".into(), "/x/b".into(), "/x/a".into()], false);
        assert_eq!(names(&list), ["a", "b"]);
        let id = list.items()[1].id;
        list.add(vec!["/x/c".into(), "/x/b".into()], false);
        assert_eq!(names(&list), ["c", "b", "a"]);
        assert_eq!(list.items()[1].id, id);
    }

    #[test]
    fn too_many_are_forgotten_unless_pinned() {
        let mut list = List::default();
        list.add(vec!["/x/a".into(), "/x/b".into()], false);
        list.pin(list.items()[0].id);
        list.add((0..MOST * 2).map(|i| format!("/y/{i}").into()).collect(), false);
        assert_eq!(list.items().len(), MOST + 1);
        assert!(list.items().last().unwrap().pinned);
    }

    #[test]
    fn what_left_goes_and_what_is_gone_is_marked() {
        let mut list = List::default();
        list.add(vec!["/x/a".into()], false);
        list.add(vec!["/x/b".into()], true);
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
