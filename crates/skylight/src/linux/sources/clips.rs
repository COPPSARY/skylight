//! X tells who has the clipboard now, and that program hands over what is on
//! it when asked. Whoever offers something has to stay to answer.

use super::{picture, tell, wanted, What};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub const LOOKS: Option<Duration> = None;

pub fn look() {}

/// How long a program gets to hand something over, or its next part.
const PATIENCE: Duration = Duration::from_secs(2);

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        INCR,
        UTF8_STRING,
        SKYLIGHT_CLIP,
        TEXT: b"text/plain;charset=utf-8",
        PNG: b"image/png",
        URIS: b"text/uri-list",
        SECRET: b"x-kde-passwordManagerHint",
        GNOME_FILES: b"x-special/gnome-copied-files",
        KDE_FILES: b"application/x-kde-cutselection",
    }
}

/// A line to X of its own with a window nobody sees, to ask and answer with.
pub struct Board {
    pub conn: RustConnection,
    pub root: Window,
    pub window: Window,
    pub atoms: Atoms,
    /// Something else was copied while this one was being read.
    again: Cell<bool>,
    /// Messages that came while an answer was awaited.
    kept: RefCell<VecDeque<Event>>,
}

impl Board {
    pub fn new(display: Option<&str>) -> Option<Self> {
        let (conn, number) = x11rb::connect(display).ok()?;
        let root = conn.setup().roots[number].root;
        let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
        let window = conn.generate_id().ok()?;
        let events = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        conn.create_window(0, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &events).ok()?;
        conn.flush().ok()?;
        Some(Self { conn, root, window, atoms, again: Cell::new(false), kept: RefCell::default() })
    }

    /// The next event, or None at that time.
    pub fn next(&self, until: Instant) -> Option<Event> {
        loop {
            if let Some(event) = self.conn.poll_for_event().ok()? {
                if matches!(event, Event::XfixesSelectionNotify(_)) {
                    self.again.set(true);
                }
                return Some(event);
            }
            let left = until.checked_duration_since(Instant::now()).filter(|t| !t.is_zero())?;
            let mut news = libc::pollfd { fd: self.conn.stream().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            unsafe { libc::poll(&mut news, 1, left.as_millis().min(1000) as i32 + 1) };
        }
    }

    /// What was put on our window, and takes it off. None when it is larger.
    fn collect(&self, most: usize) -> Option<(Atom, Vec<u8>)> {
        let long = (most / 4 + 1) as u32;
        let read = self.conn.get_property(true, self.window, self.atoms.SKYLIGHT_CLIP, AtomEnum::ANY, 0, long);
        let read = read.ok()?.reply().ok()?;
        (read.bytes_after == 0 && read.value.len() <= most).then_some((read.type_, read.value))
    }

    /// The first message that was put aside meanwhile.
    pub fn kept(&self) -> Option<Event> {
        self.kept.borrow_mut().pop_front()
    }

    fn keep(&self, event: Event) {
        if matches!(event, Event::ClientMessage(_)) {
            self.kept.borrow_mut().push_back(event);
        }
    }

    /// Asks whoever has the clipboard for one kind of what is on it.
    fn read(&self, target: Atom, most: usize) -> Option<Vec<u8>> {
        self.ask(self.atoms.CLIPBOARD, target, x11rb::CURRENT_TIME, most, PATIENCE)
    }

    /// The same for any selection. `time` is when it was handed to us, and
    /// `patience` how long each part of the answer may take.
    pub fn ask(&self, from: Atom, target: Atom, time: u32, most: usize, patience: Duration) -> Option<Vec<u8>> {
        let place = self.atoms.SKYLIGHT_CLIP;
        self.conn.delete_property(self.window, place).ok()?;
        self.conn.convert_selection(self.window, from, target, place, time).ok()?;
        self.conn.flush().ok()?;
        let until = Instant::now() + patience;
        loop {
            match self.next(until)? {
                Event::SelectionNotify(e) if e.target == target && e.selection == from => {
                    if e.property == x11rb::NONE {
                        return None;
                    }
                    break;
                }
                other => self.keep(other),
            }
        }
        let (kind, bytes) = self.collect(most)?;
        if kind != self.atoms.INCR {
            return Some(bytes);
        }
        // Too large for one go, so it comes in parts, the last one empty. Taking
        // one off asks for the next.
        let mut all = vec![];
        loop {
            let until = Instant::now() + patience;
            loop {
                match self.next(until)? {
                    Event::PropertyNotify(e) if e.window == self.window && e.atom == place && e.state == Property::NEW_VALUE => break,
                    other => self.keep(other),
                }
            }
            let (_, part) = self.collect(most)?;
            if part.is_empty() {
                return Some(all);
            }
            all.extend(part);
            if all.len() > most {
                return None;
            }
        }
    }

    /// The best of what is on the clipboard. Files are not for this list, and
    /// what a password manager marks is not even asked for.
    pub fn take(&self) -> Option<What> {
        let a = &self.atoms;
        let kinds = self.read(a.TARGETS, 1 << 16)?;
        let kinds: Vec<Atom> = kinds.as_chunks::<4>().0.iter().map(|b| u32::from_ne_bytes(*b)).collect();
        let has = |kind: Atom| kinds.contains(&kind);
        if [a.SECRET, a.GNOME_FILES, a.KDE_FILES, a.URIS].into_iter().any(has) {
            return None;
        }
        if let Some(kind) = [a.UTF8_STRING, a.TEXT].into_iter().find(|k| has(*k)) {
            return Some(What::Text(String::from_utf8(self.read(kind, super::TEXT)?).ok()?.into()));
        }
        let png = has(a.PNG).then(|| self.read(a.PNG, super::PNG))??;
        Some(What::Picture(png.into()))
    }

    /// Answers another program that wants what is offered here.
    pub fn answer(&self, offers: &[(Atom, &[u8])], e: &SelectionRequestEvent) -> Option<()> {
        // Old programs leave the place to put it unsaid.
        let place = if e.property == x11rb::NONE { e.target } else { e.property };
        let done = if e.target == self.atoms.TARGETS {
            let kinds: Vec<Atom> = [self.atoms.TARGETS].into_iter().chain(offers.iter().map(|o| o.0)).collect();
            self.conn.change_property32(PropMode::REPLACE, e.requestor, place, AtomEnum::ATOM, &kinds).is_ok()
        } else {
            // One request has a limit, which all that is kept here is below.
            let offer = offers.iter().find(|o| o.0 == e.target && o.1.len() + 64 < self.conn.maximum_request_bytes());
            offer.is_some_and(|(kind, bytes)| {
                self.conn.change_property8(PropMode::REPLACE, e.requestor, place, *kind, bytes).is_ok()
            })
        };
        let told = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: if done { place } else { x11rb::NONE },
        };
        self.conn.send_event(false, e.requestor, EventMask::NO_EVENT, told).ok()?;
        self.conn.flush().ok()
    }

    /// Offers something until another program copies.
    fn serve(&self, what: &What) -> Option<()> {
        let a = &self.atoms;
        let offers: Vec<(Atom, &[u8])> = match what {
            What::Text(text) => vec![(a.UTF8_STRING, text.as_bytes()), (a.TEXT, text.as_bytes())],
            What::Picture(png) => vec![(a.PNG, png)],
        };
        self.hold(&offers)
    }

    /// The same for something that is offered in ways of its own.
    pub fn hold(&self, offers: &[(Atom, &[u8])]) -> Option<()> {
        let a = &self.atoms;
        self.conn.set_selection_owner(self.window, a.CLIPBOARD, x11rb::CURRENT_TIME).ok()?;
        self.conn.flush().ok()?;
        loop {
            match self.conn.wait_for_event().ok()? {
                Event::SelectionRequest(e) => self.answer(offers, &e)?,
                Event::SelectionClear(_) => return None,
                _ => {}
            }
        }
    }
}

/// The window that listens now, or 0.
static LISTENS: AtomicU32 = AtomicU32::new(0);

pub fn watch(turn: u32) {
    std::thread::spawn(move || {
        let board = Board::new(None)?;
        picture::prepare();
        board.conn.xfixes_query_version(5, 0).ok()?.reply().ok()?;
        let new = SelectionEventMask::SET_SELECTION_OWNER;
        board.conn.xfixes_select_selection_input(board.window, board.atoms.CLIPBOARD, new).ok()?;
        board.conn.flush().ok()?;
        LISTENS.store(board.window, SeqCst);
        while wanted(turn) {
            let Event::XfixesSelectionNotify(e) = board.conn.wait_for_event().ok()? else { continue };
            if e.owner == x11rb::NONE {
                continue;
            }
            while wanted(turn) {
                board.again.set(false);
                let found = board.take();
                // It may have been half of one and half of the next.
                if board.again.get() {
                    continue;
                }
                if let Some(what) = found {
                    tell(turn, what);
                }
                break;
            }
        }
        Some(())
    });
}

/// Wakes the thread that listens, which then sees that it is not wanted.
pub fn unwatch() {
    let window = LISTENS.swap(0, SeqCst);
    if window == 0 {
        return;
    }
    if let Some(board) = Board::new(None) {
        let wake = ClientMessageEvent::new(32, window, board.atoms.SKYLIGHT_CLIP, [0u32; 5]);
        let _ = board.conn.send_event(false, window, EventMask::NO_EVENT, wake);
        let _ = board.conn.sync();
    }
}

pub fn put(_: u32, what: &What) {
    let what = what.clone();
    std::thread::spawn(move || Board::new(None)?.serve(&what));
}

/// A screen that nobody sees, for tests.
#[cfg(test)]
pub mod screen {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};

    pub struct Screen(Child, pub String);

    impl Screen {
        /// None where Xvfb is not installed, which it is where tests run by
        /// themselves.
        pub fn new() -> Option<Self> {
            let mut xvfb = Command::new("Xvfb");
            xvfb.args(["-displayfd", "1", "-screen", "0", "800x600x24", "-nolisten", "tcp"]);
            let started = xvfb.stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
            let Ok(mut child) = started else {
                assert!(std::env::var_os("CI").is_none(), "Xvfb is missing");
                eprintln!("skipped, as Xvfb is not installed");
                return None;
            };
            let mut number = String::new();
            BufReader::new(child.stdout.take().unwrap()).read_line(&mut number).unwrap();
            assert!(!number.trim().is_empty(), "Xvfb did not start");
            Some(Self(child, format!(":{}", number.trim())))
        }
    }

    impl Drop for Screen {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::screen::Screen;
    use super::*;

    /// Offers these on the clipboard, in parts if asked to, until all is over.
    fn offer(screen: &Screen, offers: Vec<(&'static [u8], Vec<u8>)>, parts: bool) {
        let board = Board::new(Some(&screen.1)).unwrap();
        let atom = |name: &[u8]| board.conn.intern_atom(false, name).unwrap().reply().unwrap().atom;
        let offers: Vec<(Atom, Vec<u8>)> = offers.into_iter().map(|(name, bytes)| (atom(name), bytes)).collect();
        board.conn.set_selection_owner(board.window, board.atoms.CLIPBOARD, x11rb::CURRENT_TIME).unwrap();
        board.conn.sync().unwrap();
        std::thread::spawn(move || {
            let all: Vec<(Atom, &[u8])> = offers.iter().map(|(kind, bytes)| (*kind, &bytes[..])).collect();
            while let Ok(event) = board.conn.wait_for_event() {
                match event {
                    Event::SelectionRequest(e) if parts && e.target != board.atoms.TARGETS => {
                        let bytes = all.iter().find(|o| o.0 == e.target).unwrap().1;
                        in_parts(&board, bytes, &e);
                    }
                    Event::SelectionRequest(e) => board.answer(&all, &e).unwrap(),
                    Event::SelectionClear(_) => return,
                    _ => {}
                }
            }
        });
    }

    /// Hands something over the way programs do that have a lot of it.
    fn in_parts(board: &Board, bytes: &[u8], e: &SelectionRequestEvent) {
        let conn = &board.conn;
        let events = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        conn.change_window_attributes(e.requestor, &events).unwrap();
        let size = [bytes.len() as u32];
        conn.change_property32(PropMode::REPLACE, e.requestor, e.property, board.atoms.INCR, &size).unwrap();
        let told = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time, requestor: e.requestor,
            selection: e.selection, target: e.target, property: e.property,
        };
        conn.send_event(false, e.requestor, EventMask::NO_EVENT, told).unwrap();
        conn.flush().unwrap();
        for part in bytes.chunks(50_000).chain([&[][..]]) {
            loop {
                if let Event::PropertyNotify(p) = conn.wait_for_event().unwrap() {
                    if p.atom == e.property && p.state == Property::DELETE {
                        break;
                    }
                }
            }
            conn.change_property8(PropMode::REPLACE, e.requestor, e.property, e.target, part).unwrap();
            conn.flush().unwrap();
        }
    }

    const TEXT: &[u8] = b"UTF8_STRING";
    const PLAIN: &[u8] = b"text/plain;charset=utf-8";
    const PICTURE: &[u8] = b"image/png";

    #[test]
    fn what_was_copied_is_read_in_one_go_or_in_parts() {
        let Some(screen) = Screen::new() else { return };
        let board = Board::new(Some(&screen.1)).unwrap();
        // Nobody has anything yet.
        assert_eq!(board.take(), None);
        offer(&screen, vec![(TEXT, "a\u{1794}\r\n".into())], false);
        assert_eq!(board.take(), Some(What::Text("a\u{1794}\r\n".into())));
        let long = "0123456789".repeat(40_000);
        offer(&screen, vec![(TEXT, long.clone().into())], true);
        assert_eq!(board.take(), Some(What::Text(long.into())));
        // A table comes as a picture too.
        offer(&screen, vec![(PICTURE, vec![1]), (PLAIN, "cell".into())], false);
        assert_eq!(board.take(), Some(What::Text("cell".into())));
        offer(&screen, vec![(PICTURE, vec![7; 300_000])], true);
        assert_eq!(board.take(), Some(What::Picture(vec![7; 300_000].into())));
        offer(&screen, vec![(TEXT, vec![b'x'; super::super::TEXT + 1])], true);
        assert_eq!(board.take(), None);
    }

    #[test]
    fn secrets_and_files_are_left_alone() {
        let Some(screen) = Screen::new() else { return };
        let board = Board::new(Some(&screen.1)).unwrap();
        for mark in [&b"x-kde-passwordManagerHint"[..], b"x-special/gnome-copied-files", b"text/uri-list"] {
            offer(&screen, vec![(TEXT, "secret".into()), (mark, "secret".into())], false);
            assert_eq!(board.take(), None);
        }
    }

    #[test]
    fn what_is_put_there_is_told_and_can_be_taken() {
        let Some(screen) = Screen::new() else { return };
        let board = Board::new(Some(&screen.1)).unwrap();
        board.conn.xfixes_query_version(5, 0).unwrap().reply().unwrap();
        let new = SelectionEventMask::SET_SELECTION_OWNER;
        board.conn.xfixes_select_selection_input(board.window, board.atoms.CLIPBOARD, new).unwrap();
        board.conn.sync().unwrap();
        // Larger than what fits in a request of the usual size.
        for what in [What::Text("again".into()), What::Picture(vec![9; 3_000_000].into())] {
            let (name, offered) = (screen.1.clone(), what.clone());
            std::thread::spawn(move || Board::new(Some(&name)).unwrap().serve(&offered));
            let until = Instant::now() + PATIENCE;
            while !matches!(board.next(until).expect("told of it"), Event::XfixesSelectionNotify(_)) {}
            assert_eq!(board.take(), Some(what));
        }
    }
}
