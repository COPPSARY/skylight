//! Takes something out of the island and into another app, the way X does it:
//! we tell the window under the pointer what comes, it says whether it wants
//! that, and asks for it once the button is let go. This has a thread and a line
//! to X of its own, so that the island goes on meanwhile.

use crate::i18n::tr;
use crate::sources::clips::os::Board;
use crate::sources::clips::What;
use crate::sources::shelf::Thing;
use crate::sources::{post, Event as News};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

/// How often the pointer is looked at, only while something is dragged.
const BEAT: Duration = Duration::from_millis(12);
/// How long a window gets to say whether it wants it, once let go.
const ANSWER: Duration = Duration::from_millis(800);
/// How long it gets to take it all.
const TAKE: Duration = Duration::from_secs(10);
const VERSION: u32 = 5;
/// The key to give up, which is the same on every keyboard.
const ESCAPE: usize = 9;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware,
        XdndProxy,
        XdndSelection,
        XdndTypeList,
        XdndEnter,
        XdndPosition,
        XdndStatus,
        XdndLeave,
        XdndDrop,
        XdndFinished,
        XdndActionCopy,
    }
}

/// Starts to drag it, with the button held down. `Event::Dropped` tells when
/// it is over. False if it cannot be.
pub fn start(window: u32, what: &What) -> bool {
    if crate::wayland::active() {
        return hand_over(named(what));
    }
    let what = what.clone();
    begin(window, move || Drag::new(None, &what, folder()))
}

/// The same for what is on the shelf.
pub fn start_things(window: u32, things: Vec<Thing>) -> bool {
    if crate::wayland::active() {
        return hand_over(named_things(&things));
    }
    begin(window, move || Drag::things(None, &things))
}

fn begin(window: u32, make: impl FnOnce() -> Option<Drag> + Send + 'static) -> bool {
    std::thread::spawn(move || {
        if let Some(mut drag) = make() {
            crate::catch::ours(drag.board.window);
            drag.own();
            drag.hand(window);
            drag.run();
            drag.unhand(window);
        }
        post(News::Dropped);
    });
    true
}

/// Hands it to the island's Wayland surface to drag.
fn hand_over(offers: Option<crate::wayland::Offers>) -> bool {
    offers.map(crate::wayland::offer).is_some()
}

/// Text under all the names that Wayland apps ask for it by.
fn texts(text: &[u8]) -> impl Iterator<Item = (String, Vec<u8>)> + '_ {
    ["text/plain;charset=utf-8", "UTF8_STRING", "TEXT", "text/plain"].into_iter().map(|kind| (kind.into(), text.to_vec()))
}

fn named(what: &What) -> Option<crate::wayland::Offers> {
    Some(match what {
        What::Text(text) => {
            let link = what.link().map(|l| ("text/uri-list".into(), format!("{l}\r\n").into_bytes()));
            link.into_iter().chain(texts(text.as_bytes())).collect()
        }
        What::Picture(png) => {
            let path = folder().and_then(|f| file(&f, png));
            let path = path.map(|p| ("text/uri-list".into(), p.into_bytes()));
            [("image/png".into(), png.to_vec())].into_iter().chain(path).collect()
        }
    })
}

fn named_things(things: &[Thing]) -> Option<crate::wayland::Offers> {
    let mut all = vec![];
    for (kind, bytes) in crate::catch::kinds(things)? {
        match kind {
            "UTF8_STRING" => all.extend(texts(&bytes)),
            "TEXT" => {}
            _ => all.push((kind.into(), bytes)),
        }
    }
    Some(all)
}

/// Where pictures become files, for apps that only take those. It is in
/// memory, for this user only, and emptied as the island leaves.
fn folder() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(|v| Path::new(&v).join("skylight-drag"))
}

/// Deletes those files. The app that got one may still have been reading it
/// when it was dropped.
pub fn tidy() {
    if let Some(folder) = folder() {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// Writes a picture where only this user can read it, and says where, the way
/// file managers want to hear it.
fn file(folder: &Path, png: &[u8]) -> Option<String> {
    use std::io::Write;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder).ok()?;
    let free = (1..1000).find_map(|n| {
        let name = if n == 1 { format!("{}.png", tr("Picture")) } else { format!("{} {n}.png", tr("Picture")) };
        let path = folder.join(name);
        let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).ok()?;
        Some((path, file))
    });
    let (path, mut file) = free?;
    file.write_all(png).ok()?;
    Some(crate::catch::address(&path) + "\r\n")
}

/// A window that takes things: itself, where to tell it, and in which version.
#[derive(Clone, Copy, PartialEq)]
struct Target {
    window: Window,
    tell: Window,
    version: u32,
}

struct Drag {
    board: Board,
    atoms: Atoms,
    offers: Vec<(Atom, Vec<u8>)>,
    /// A picture that becomes a file as soon as somebody wants one, and where.
    picture: Option<(Vec<u8>, PathBuf)>,
}

impl Drag {
    fn new(display: Option<&str>, what: &What, folder: Option<PathBuf>) -> Option<Self> {
        let board = Board::new(display)?;
        let a = &board.atoms;
        let mut picture = None;
        let offers = match what {
            What::Text(text) => {
                let link = what.link().map(|l| (a.URIS, format!("{l}\r\n").into_bytes()));
                let text = [a.UTF8_STRING, a.TEXT].map(|kind| (kind, text.as_bytes().to_vec()));
                link.into_iter().chain(text).collect()
            }
            What::Picture(png) => {
                picture = folder.map(|f| (png.to_vec(), f));
                let file = picture.is_some().then(|| (a.URIS, vec![]));
                [(a.PNG, png.to_vec())].into_iter().chain(file).collect::<Vec<_>>()
            }
        };
        Self::with(board, offers, picture)
    }

    fn things(display: Option<&str>, things: &[Thing]) -> Option<Self> {
        let board = Board::new(display)?;
        let offers = crate::catch::offer(&board, things)?;
        Self::with(board, offers, None)
    }

    fn with(board: Board, offers: Vec<(Atom, Vec<u8>)>, picture: Option<(Vec<u8>, PathBuf)>) -> Option<Self> {
        let atoms = Atoms::new(&board.conn).ok()?.reply().ok()?;
        let kinds: Vec<Atom> = offers.iter().map(|o| o.0).collect();
        board.conn.change_property32(PropMode::REPLACE, board.window, atoms.XdndTypeList, AtomEnum::ATOM, &kinds).ok()?;
        Some(Self { board, atoms, offers, picture })
    }

    /// Says that something is dragged now.
    fn own(&self) -> Option<()> {
        self.board.conn.set_selection_owner(self.board.window, self.atoms.XdndSelection, x11rb::CURRENT_TIME).ok()?;
        self.board.conn.sync().ok()
    }

    /// Shows a hand for as long as the button that was pressed on `window` is
    /// held.
    fn hand(&self, window: Window) -> Option<()> {
        const HAND: u16 = 52;
        let conn = &self.board.conn;
        let (font, cursor) = (conn.generate_id().ok()?, conn.generate_id().ok()?);
        conn.open_font(font, b"cursor").ok()?;
        conn.create_glyph_cursor(cursor, font, font, HAND, HAND + 1, 0, 0, 0, 0xffff, 0xffff, 0xffff).ok()?;
        conn.change_window_attributes(window, &ChangeWindowAttributesAux::new().cursor(cursor)).ok()?;
        conn.close_font(font).ok()?;
        conn.flush().ok()
    }

    fn unhand(&self, window: Window) {
        let none = ChangeWindowAttributesAux::new().cursor(x11rb::NONE);
        let _ = self.board.conn.change_window_attributes(window, &none);
        let _ = self.board.conn.sync();
    }

    fn number(&self, window: Window, what: Atom) -> Option<u32> {
        let read = self.board.conn.get_property(false, window, what, AtomEnum::ANY, 0, 1).ok()?.reply().ok()?;
        let first = read.value32()?.next();
        first
    }

    fn target(&self, window: Window) -> Option<Target> {
        // A window can have another one answer for it, which then says so too.
        let proxy = self.number(window, self.atoms.XdndProxy);
        let tell = proxy.filter(|p| self.number(*p, self.atoms.XdndProxy) == Some(*p)).unwrap_or(window);
        let version = self.number(tell, self.atoms.XdndAware)?.min(VERSION);
        // Older ones are from the last century.
        (version >= 3).then_some(Target { window, tell, version })
    }

    /// Whether the button is still held, where the pointer is, and the window
    /// there that takes things.
    fn look(&self) -> Option<(bool, (i16, i16), Option<Target>)> {
        let mut at = self.board.conn.query_pointer(self.board.root).ok()?.reply().ok()?;
        let (held, spot) = (at.mask.contains(KeyButMask::BUTTON1), (at.root_x, at.root_y));
        // The outermost one that does, going in from the desktop.
        let mut target = None;
        while at.child != x11rb::NONE && target.is_none() {
            let window = at.child;
            target = self.target(window);
            // It may be gone by now.
            let Some(next) = self.board.conn.query_pointer(window).ok()?.reply().ok() else { break };
            at = next;
        }
        // Nothing there does, but the desktop itself may.
        Some((held, spot, target.or_else(|| self.target(self.board.root))))
    }

    fn gave_up(&self) -> bool {
        let keys = self.board.conn.query_keymap().ok().and_then(|c| c.reply().ok());
        keys.is_some_and(|k| k.keys[ESCAPE / 8] & 1 << (ESCAPE % 8) != 0)
    }

    fn tell(&self, to: Target, what: Atom, rest: [u32; 4]) {
        let [a, b, c, d] = rest;
        let message = ClientMessageEvent::new(32, to.window, what, [self.board.window, a, b, c, d]);
        // Should it be gone, X says so later, which is not read as an answer.
        let _ = self.board.conn.send_event(false, to.tell, EventMask::NO_EVENT, message);
        // Until X has it, as the last one could be lost when the line is closed.
        let _ = self.board.conn.sync();
    }

    /// Hands over what a window asks for.
    fn give(&mut self, e: &SelectionRequestEvent) {
        if e.target == self.board.atoms.URIS {
            if let Some((png, folder)) = self.picture.take() {
                let uri = file(&folder, &png).unwrap_or_default();
                for offer in self.offers.iter_mut().filter(|o| o.0 == e.target) {
                    offer.1 = uri.clone().into_bytes();
                }
            }
        }
        let offers: Vec<(Atom, &[u8])> = self.offers.iter().map(|o| (o.0, &o.1[..])).collect();
        self.board.answer(&offers, e);
    }

    /// Drags it until the button is let go. True if somebody took it.
    fn run(&mut self) -> bool {
        let mut over: Option<Target> = None;
        // Whether that one wants it, and since when an answer is awaited.
        let (mut wanted, mut asked): (bool, Option<Instant>) = (false, None);
        let mut told = None;
        let mut let_go: Option<Instant> = None;
        loop {
            let Some((held, spot, target)) = self.look() else { return false };
            if !held && let_go.is_none() {
                let_go = Some(Instant::now());
            }
            if held && self.gave_up() {
                if let Some(old) = over {
                    self.tell(old, self.atoms.XdndLeave, [0; 4]);
                }
                return false;
            }
            // Where it was let go counts, and not where the pointer went since.
            if held && target != over {
                if let Some(old) = over {
                    self.tell(old, self.atoms.XdndLeave, [0; 4]);
                }
                (over, wanted, asked, told) = (target, false, None, None);
                if let Some(new) = target {
                    let mut kinds = self.offers.iter().map(|o| o.0).chain([0; 3]);
                    let more = u32::from(self.offers.len() > 3);
                    let mut next = || kinds.next().unwrap_or(0);
                    self.tell(new, self.atoms.XdndEnter, [new.version << 24 | more, next(), next(), next()]);
                }
            }
            if let Some(to) = over {
                // The next one only after an answer to the last.
                if held && told != Some(spot) && asked.is_none_or(|t| t.elapsed() > ANSWER) {
                    let at = (spot.0 as u16 as u32) << 16 | spot.1 as u16 as u32;
                    self.tell(to, self.atoms.XdndPosition, [0, at, x11rb::CURRENT_TIME, self.atoms.XdndActionCopy]);
                    (told, asked) = (Some(spot), Some(Instant::now()));
                }
            }
            if let Some(since) = let_go {
                let Some(to) = over else { return false };
                if asked.is_none() || since.elapsed() > ANSWER {
                    if wanted {
                        self.tell(to, self.atoms.XdndDrop, [0, x11rb::CURRENT_TIME, 0, 0]);
                        return self.wait(to);
                    }
                    self.tell(to, self.atoms.XdndLeave, [0; 4]);
                    return false;
                }
            }
            let until = Instant::now() + BEAT;
            while let Some(event) = self.board.next(until) {
                match event {
                    Event::ClientMessage(e) if e.type_ == self.atoms.XdndStatus => {
                        let data = e.data.as_data32();
                        if over.is_some_and(|o| o.window == data[0]) {
                            (wanted, asked) = (data[1] & 1 != 0, None);
                        }
                    }
                    // Some look at it before it is dropped.
                    Event::SelectionRequest(e) => self.give(&e),
                    _ => {}
                }
            }
        }
    }

    /// Hands it over, until the window says that it has it.
    fn wait(&mut self, to: Target) -> bool {
        let until = Instant::now() + TAKE;
        while let Some(event) = self.board.next(until) {
            match event {
                Event::SelectionRequest(e) => self.give(&e),
                Event::ClientMessage(e) if e.type_ == self.atoms.XdndFinished && e.data.as_data32()[0] == to.window => {
                    // Before version 5 it does not say how it went.
                    return to.version < 5 || e.data.as_data32()[1] & 1 != 0;
                }
                _ => {}
            }
        }
        false
    }
}

/// Drags things until they are let go, as another app would. True if somebody
/// took them.
#[cfg(test)]
pub fn carry(display: Option<&str>, things: &[Thing]) -> Option<bool> {
    let mut drag = Drag::things(display, things)?;
    drag.own()?;
    Some(drag.run())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::clips::os::screen::Screen;
    use x11rb::protocol::xtest::ConnectionExt as _;

    /// An app with one window that takes what is dropped on it.
    struct App {
        board: Board,
        atoms: Atoms,
        window: Window,
    }

    impl App {
        fn new(screen: &Screen, at: i16) -> Self {
            let board = Board::new(Some(&screen.1)).unwrap();
            let atoms = Atoms::new(&board.conn).unwrap().reply().unwrap();
            let conn = &board.conn;
            // In a frame, as desktops put them.
            let (frame, window) = (conn.generate_id().unwrap(), conn.generate_id().unwrap());
            let plain = CreateWindowAux::new().override_redirect(1);
            conn.create_window(0, frame, board.root, at, 0, 200, 200, 0, WindowClass::INPUT_OUTPUT, 0, &plain).unwrap();
            conn.create_window(0, window, frame, 0, 20, 200, 180, 0, WindowClass::INPUT_OUTPUT, 0, &plain).unwrap();
            conn.change_property32(PropMode::REPLACE, window, atoms.XdndAware, AtomEnum::ATOM, &[5]).unwrap();
            conn.map_window(window).unwrap();
            conn.map_window(frame).unwrap();
            conn.sync().unwrap();
            Self { board, atoms, window }
        }

        /// The next message of the drag, with its numbers.
        fn hear(&self) -> Option<(Atom, [u32; 5])> {
            let until = Instant::now() + Duration::from_secs(3);
            loop {
                if let Event::ClientMessage(e) = self.board.next(until)? {
                    return Some((e.type_, e.data.as_data32()));
                }
            }
        }

        fn say(&self, to: Window, what: Atom, yes: bool) {
            let data = [self.window, u32::from(yes), 0, 0, self.atoms.XdndActionCopy];
            let message = ClientMessageEvent::new(32, to, what, data);
            self.board.conn.send_event(false, to, EventMask::NO_EVENT, message).unwrap();
            self.board.conn.sync().unwrap();
        }

        /// Asks for what is dragged, in one of its kinds.
        fn ask(&self, kind: Atom) -> Vec<u8> {
            let (conn, place) = (&self.board.conn, self.board.atoms.SKYLIGHT_CLIP);
            conn.convert_selection(self.window, self.atoms.XdndSelection, kind, place, x11rb::CURRENT_TIME).unwrap();
            conn.sync().unwrap();
            let until = Instant::now() + Duration::from_secs(3);
            while !matches!(self.board.next(until).expect("an answer"), Event::SelectionNotify(_)) {}
            conn.get_property(true, self.window, place, AtomEnum::ANY, 0, 1 << 20).unwrap().reply().unwrap().value
        }

        fn point(&self, x: i16, y: i16) {
            self.board.conn.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, self.board.root, x, y, 0).unwrap();
            self.board.conn.sync().unwrap();
        }

        fn button(&self, down: bool) {
            let kind = if down { BUTTON_PRESS_EVENT } else { BUTTON_RELEASE_EVENT };
            self.board.conn.xtest_fake_input(kind, 1, 0, self.board.root, 0, 0, 0).unwrap();
            self.board.conn.sync().unwrap();
        }
    }

    fn drag(screen: &Screen, what: What, folder: Option<PathBuf>) -> std::thread::JoinHandle<bool> {
        let name = screen.1.clone();
        std::thread::spawn(move || {
            let mut drag = Drag::new(Some(&name), &what, folder).unwrap();
            drag.own().unwrap();
            drag.run()
        })
    }

    #[test]
    fn a_text_goes_to_the_window_it_is_dropped_on() {
        let Some(screen) = Screen::new() else { return };
        let (first, app) = (App::new(&screen, 0), App::new(&screen, 300));
        app.point(100, 100);
        app.button(true);
        let done = drag(&screen, What::Text("https://example.com/a".into()), None);
        // It comes by the first one, which hears that it left again.
        let (kind, data) = first.hear().unwrap();
        assert_eq!((kind, data[1] >> 24), (first.atoms.XdndEnter, 5));
        assert_eq!(first.hear().unwrap().0, first.atoms.XdndPosition);
        first.say(data[0], first.atoms.XdndStatus, true);
        app.point(400, 100);
        assert_eq!(first.hear().unwrap().0, first.atoms.XdndLeave);

        let (kind, data) = app.hear().unwrap();
        assert_eq!(kind, app.atoms.XdndEnter);
        assert!(data[2..].contains(&app.board.atoms.UTF8_STRING) && data[2..].contains(&app.board.atoms.URIS));
        let (kind, data) = app.hear().unwrap();
        assert_eq!((kind, data[2]), (app.atoms.XdndPosition, 400 << 16 | 100));
        app.say(data[0], app.atoms.XdndStatus, true);
        app.button(false);
        assert_eq!(app.hear().unwrap().0, app.atoms.XdndDrop);
        assert_eq!(app.ask(app.board.atoms.UTF8_STRING), b"https://example.com/a");
        assert_eq!(app.ask(app.board.atoms.URIS), b"https://example.com/a\r\n");
        app.say(data[0], app.atoms.XdndFinished, true);
        assert!(done.join().unwrap());
    }

    #[test]
    fn a_picture_becomes_a_file_only_when_one_is_wanted() {
        let Some(screen) = Screen::new() else { return };
        let app = App::new(&screen, 0);
        let folder = std::env::temp_dir().join(format!("skylight drag {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        app.point(100, 100);
        app.button(true);
        let done = drag(&screen, What::Picture(vec![7; 400_000].into()), Some(folder.clone()));
        let from = app.hear().unwrap().1[0];
        assert_eq!(app.hear().unwrap().0, app.atoms.XdndPosition);
        app.say(from, app.atoms.XdndStatus, true);
        app.button(false);
        assert_eq!(app.hear().unwrap().0, app.atoms.XdndDrop);
        assert_eq!(app.ask(app.board.atoms.PNG), vec![7; 400_000]);
        assert!(!folder.exists());
        let uri = String::from_utf8(app.ask(app.board.atoms.URIS)).unwrap();
        assert!(uri.starts_with("file:///") && uri.ends_with("Picture.png\r\n") && uri.contains("skylight%20drag"), "{uri}");
        assert_eq!(std::fs::read(folder.join("Picture.png")).unwrap(), vec![7; 400_000]);
        app.say(from, app.atoms.XdndFinished, true);
        assert!(done.join().unwrap());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_is_dropped_where_it_is_not_wanted() {
        let Some(screen) = Screen::new() else { return };
        let app = App::new(&screen, 0);
        app.point(100, 100);
        // Often, as what is said last must arrive every time.
        for _ in 0..20 {
            app.button(true);
            let done = drag(&screen, What::Text("a".into()), None);
            let from = app.hear().unwrap().1[0];
            assert_eq!(app.hear().unwrap().0, app.atoms.XdndPosition);
            app.say(from, app.atoms.XdndStatus, false);
            app.button(false);
            assert_eq!(app.hear().unwrap().0, app.atoms.XdndLeave);
            assert!(!done.join().unwrap());
        }
        // Nor on the bare desktop.
        app.point(700, 500);
        app.button(true);
        let done = drag(&screen, What::Text("a".into()), None);
        std::thread::sleep(Duration::from_millis(100));
        app.button(false);
        assert!(!done.join().unwrap());
    }
}
