//! Notices files and links that are dragged anywhere, and files that are copied,
//! and takes what is dropped on the island.
//!
//! macOS tells nobody that a drag begins. The board that holds what is dragged
//! counts, though, so it is looked at while the button is held in another app.

use crate::i18n::tr;
use crate::sources::shelf::{News, Thing, LONG};
use crate::sources::{parcel, post, Event};
use skylight_mac::board::{Board, FILE, LINK, PNG, TEXT};
use skylight_mac::catching::{self, Moment};
use skylight_mac::host;
use std::cell::Cell;
use windows::core::Result;
use windows::Win32::Foundation::HWND;

/// Marks what the island put on the clipboard itself.
const MINE: &str = "app.skylight.shelf";
/// What password managers mark it with, see nspasteboard.org.
const SECRET: [&str; 3] = ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "com.agilebits.onepassword"];
/// What a link is called.
const NAME: &str = "public.url-name";

#[derive(Clone, Copy, Default)]
struct State {
    /// The count of the board when the button went down.
    count: isize,
    /// Whether the island opens for what is dragged, once that is known.
    wanted: Option<bool>,
    above: bool,
    /// The count of the clipboard when it was last looked at, and of what was read.
    copied: isize,
    read: isize,
}

thread_local!(static STATE: Cell<State> = const { Cell::new(State { count: 0, wanted: None, above: false, copied: 0, read: 0 }) });

fn change(f: impl FnOnce(&mut State)) {
    let mut state = STATE.get();
    f(&mut state);
    STATE.set(state);
}

fn tell(news: News) {
    post(Event::Shelf(news));
}

/// Starts to notice files. `copies` also follows the clipboard.
pub fn start(input: HWND, copies: bool) -> Result<()> {
    let copied = if copies { Board::general().count() } else { 0 };
    STATE.set(State { count: Board::dragged().count(), copied, read: copied, ..State::default() });
    catching::start(input, hear, copies.then_some(look as fn()));
    Ok(())
}

pub fn stop() {
    catching::stop();
    STATE.set(State::default());
}

fn hear(moment: Moment) -> bool {
    let state = STATE.get();
    match moment {
        Moment::Pressed => {
            let count = Board::dragged().count();
            change(|s| (s.count, s.wanted, s.above) = (count, None, false));
        }
        Moment::Moved if state.wanted.is_none() => {
            let board = Board::dragged();
            if board.count() != state.count {
                let kinds = board.kinds();
                // It may not be filled yet.
                if !kinds.is_empty() {
                    learned(kind_of(&kinds).is_some_and(|k| k != Kind::Text));
                }
            }
        }
        Moment::Moved => {}
        // Above the island it is dropped, or leaves, right after.
        Moment::Released if !state.above => over(),
        Moment::Released => {}
        Moment::Entered(board) => {
            let good = kind_of(&board.kinds()).is_some();
            if good {
                // A text is not wanted at first, but it is once it is here.
                learned(true);
                change(|s| s.above = true);
                tell(News::Above(true));
            }
            return good;
        }
        Moment::Left => {
            if state.above {
                change(|s| s.above = false);
                tell(News::Above(false));
            }
            if !host::held(1) {
                over();
            }
        }
        Moment::Dropped(board) => {
            change(|s| (s.wanted, s.above) = (None, false));
            // Until the files that are only promised are there.
            if let Some(all) = take(board) {
                tell(News::Dropped(all));
            }
            tell(News::Above(false));
        }
    }
    true
}

fn learned(wanted: bool) {
    let was = STATE.get().wanted;
    if was.is_none() || (wanted && was == Some(false)) {
        change(|s| s.wanted = Some(wanted));
        if wanted {
            tell(News::Near);
        }
    }
}

/// The drag ended.
fn over() {
    if STATE.get().wanted == Some(true) {
        tell(News::Over);
    }
    change(|s| s.wanted = None);
}

/// What kind of thing is offered.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Files,
    /// Files that are not on the disk yet.
    Promised,
    Link,
    Picture,
    Text,
}

fn kind_of(kinds: &[String]) -> Option<Kind> {
    let has = |kind: &str| kinds.iter().any(|k| k == kind);
    if has(FILE) {
        Some(Kind::Files)
    } else if catching::promises(kinds) {
        Some(Kind::Promised)
    } else if has(LINK) {
        Some(Kind::Link)
    } else if has(TEXT) {
        Some(Kind::Text)
    } else {
        (has(PNG) || has("public.tiff")).then_some(Kind::Picture)
    }
}

/// Everything that is offered. None if it comes later.
fn take(board: &Board) -> Option<Vec<Thing>> {
    let kind = kind_of(&board.kinds());
    if kind == Some(Kind::Promised) {
        let arrived = |path: Option<_>| match path {
            Some(path) => tell(News::Dropped(vec![Thing::File(path)])),
            None => tell(News::Over),
        };
        if parcel::room().is_some_and(|folder| catching::receive(board, &folder, arrived)) {
            return None;
        }
    }
    Some(match kind {
        None => vec![],
        Some(Kind::Files) => board.files().into_iter().map(Thing::File).collect(),
        Some(Kind::Picture) => picture(board).into_iter().collect(),
        _ => {
            let names = board.each(NAME);
            let links = board.each(LINK).into_iter().enumerate();
            let links: Vec<Thing> = links.filter_map(|(i, url)| Thing::link(&url, names.get(i).map_or("", |n| n))).collect();
            if links.is_empty() { text(board).into_iter().collect() } else { links }
        }
    })
}

fn text(board: &Board) -> Option<Thing> {
    let text: String = board.text()?.chars().take(LONG).collect();
    let link = Thing::link(&text, "");
    (!text.trim().is_empty()).then(|| link.unwrap_or(Thing::Text(text)))
}

fn picture(board: &Board) -> Option<Thing> {
    let png = board.bytes(PNG).or_else(|| skylight_mac::cf::png(&board.bytes("public.tiff")?))?;
    parcel::put(&parcel::room()?, &parcel::safe(&format!("{}.png", tr("Picture"))), &png).map(Thing::File)
}

/// Looks for files that were just copied elsewhere. An app may still be adding
/// to what it copies, so a new count has to be seen twice.
fn look() {
    let board = Board::general();
    let (state, count) = (STATE.get(), board.count());
    change(|s| s.copied = count);
    if count != state.copied || count == state.read {
        return;
    }
    change(|s| s.read = count);
    if let Some(files) = copied(&board) {
        tell(News::Copied(files, false));
    }
}

fn copied(board: &Board) -> Option<Vec<Thing>> {
    let kinds = board.kinds();
    let has = |kind: &str| kinds.iter().any(|k| k == kind);
    if !has(FILE) || has(MINE) || SECRET.into_iter().any(has) {
        return None;
    }
    let files: Vec<Thing> = board.files().into_iter().map(Thing::File).collect();
    (!files.is_empty()).then_some(files)
}

/// Copies them, for Command+V in another app.
pub fn copy(things: &[Thing]) -> Result<()> {
    put_on(&Board::general(), things);
    Ok(())
}

fn put_on(board: &Board, things: &[Thing]) {
    if things.iter().any(|t| t.path().is_some()) {
        let Some(files) = parcel::files(things) else { return };
        board.clear();
        board.add_files(&files);
    } else {
        board.clear();
        board.add_text(TEXT, &things.iter().map(Thing::text).collect::<Vec<_>>().join("\n"));
        if let [Thing::Link { url, .. }] = things {
            board.add_text(LINK, url);
        }
    }
    board.add_text(MINE, "");
}

/// Opens a file with the app that is for it, and a link in the browser.
pub fn open(what: &Thing) {
    match what {
        // It starts with a slash, so it cannot be taken for an option.
        Thing::File(path) => crate::launch::web(&path.to_string_lossy()),
        Thing::Link { url, .. } => crate::launch::web(url),
        Thing::Text(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_out_comes_back_the_same() {
        let board = Board::unique();
        let link = Thing::link("https://example.com/a?b=c", "").unwrap();
        for things in [
            vec![Thing::File("/etc/hosts".into()), Thing::File("/tmp/a b.txt".into())],
            vec![link.clone()],
            vec![Thing::Text("two\nlines".into())],
        ] {
            put_on(&board, &things);
            assert_eq!(take(&board), Some(things));
            // What it copied itself is not told.
            assert_eq!(copied(&board), None);
        }
        // An address that is only text is a link too.
        put_on(&board, &[Thing::Text("https://example.com/a?b=c".into())]);
        assert_eq!(take(&board), Some(vec![link]));
    }

    #[test]
    fn files_that_are_copied_elsewhere_are_told_unless_they_are_secret() {
        let board = Board::unique();
        board.clear();
        board.add_files(&["/etc/hosts".into()]);
        assert_eq!(copied(&board), Some(vec![Thing::File("/etc/hosts".into())]));
        board.add_text(SECRET[0], "");
        assert_eq!(copied(&board), None);
    }

    #[test]
    fn files_come_before_links_and_those_before_text() {
        let kind = |all: &[&str]| kind_of(&all.iter().map(|k| k.to_string()).collect::<Vec<_>>());
        assert_eq!(kind(&[TEXT, LINK, FILE]), Some(Kind::Files));
        assert_eq!(kind(&[LINK, "com.apple.pasteboard.promised-file-content-type"]), Some(Kind::Promised));
        assert_eq!(kind(&[TEXT, LINK]), Some(Kind::Link));
        assert_eq!(kind(&[PNG, TEXT]), Some(Kind::Text));
        assert_eq!(kind(&[PNG]), Some(Kind::Picture));
        assert_eq!(kind(&["other"]), None);
    }
}
