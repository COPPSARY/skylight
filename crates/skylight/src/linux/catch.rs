//! Notices files and links that are dragged anywhere, and files that are copied,
//! and takes what is dropped on the island, the way X does it. On Wayland the
//! desktop does the same for windows of X programs, as the island's is.
//!
//! What another app is asked for can take a while, so this has a thread and a
//! line to X of its own. The window of the island belongs to another line, which
//! passes on what it is told about a drag.

use crate::sources::clips::os::Board;
use crate::sources::shelf::{News, Thing, LONG};
use crate::sources::{parcel, post, Event as Told};
use crate::i18n::tr;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::core::Result;
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

/// How often the button is looked at, only while something is dragged.
const BEAT: Duration = Duration::from_millis(30);
/// How long an app gets to say what it drags.
const PATIENCE: Duration = Duration::from_millis(600);
/// Let go, the drop comes this soon if it is on the island, and else is over.
const DROP: Duration = Duration::from_millis(1000);
const GONE: Duration = Duration::from_millis(60);
/// Over windows of Wayland nobody tells X of the button. The island then waits
/// this long for something to be brought to it.
const UNSEEN: Duration = Duration::from_secs(8);
/// How long an app gets to answer, and the most that is taken from it.
const ANSWER: Duration = Duration::from_secs(2);
const LARGE: usize = 1 << 28;
const VERSION: u32 = 5;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        XdndAware,
        XdndSelection,
        XdndTypeList,
        XdndEnter,
        XdndPosition,
        XdndStatus,
        XdndLeave,
        XdndDrop,
        XdndFinished,
        XdndActionCopy,
        MINE: b"SKYLIGHT_SHELF",
        MOZ: b"text/x-moz-url",
        PLAIN: b"text/plain",
        JPEG: b"image/jpeg",
        GIF: b"image/gif",
        WEBP: b"image/webp",
    }
}

/// Which start of this is the one that counts.
static TURN: AtomicU32 = AtomicU32::new(0);
/// The window that listens now, that of the island, and the messages that say
/// where a drag is and that it left. 0 while there is none.
static LISTENS: AtomicU32 = AtomicU32::new(0);
static ISLAND: AtomicU32 = AtomicU32::new(0);
static MOVES: AtomicU32 = AtomicU32::new(0);
static LEAVES: AtomicU32 = AtomicU32::new(0);
/// The window that the island itself drags from.
static OURS: AtomicU32 = AtomicU32::new(0);

/// Starts to notice files. `copies` also follows the clipboard.
pub fn start(island: Window, copies: bool) -> Result<()> {
    stop();
    ISLAND.store(island, SeqCst);
    let turn = TURN.load(SeqCst);
    std::thread::spawn(move || Net::new(None, island, copies)?.listen(turn));
    Ok(())
}

pub fn stop() {
    TURN.fetch_add(1, SeqCst);
    let (listens, island) = (LISTENS.swap(0, SeqCst), ISLAND.swap(0, SeqCst));
    if island == 0 {
        return;
    }
    let Some(board) = Board::new(None) else { return };
    let Some(atoms) = Atoms::new(&board.conn).ok().and_then(|c| c.reply().ok()) else { return };
    let _ = board.conn.delete_property(island, atoms.XdndAware);
    if listens != 0 {
        // It sees that it is not wanted once it wakes.
        let wake = ClientMessageEvent::new(32, listens, atoms.MINE, [0u32; 5]);
        let _ = board.conn.send_event(false, listens, EventMask::NO_EVENT, wake);
    }
    let _ = board.conn.sync();
}

/// Tells that a drag is the island's own, by the window it comes from.
pub fn ours(window: Window) {
    OURS.store(window, SeqCst);
}

/// Passes on what the window of the island was told. `over` hears where the
/// drag is on the screen, or that it left, and says whether it is on the island.
pub fn pass(conn: &impl Connection, e: &ClientMessageEvent, mut over: impl FnMut(Option<(i16, i16)>) -> bool) {
    let listens = LISTENS.load(SeqCst);
    if listens == 0 || e.format != 32 {
        return;
    }
    let mut data = e.data.as_data32();
    if e.type_ == MOVES.load(SeqCst) {
        // A place that nobody uses.
        data[1] = over(Some(((data[2] >> 16) as i16, data[2] as i16))).into();
    } else if e.type_ == LEAVES.load(SeqCst) {
        over(None);
    }
    let same = ClientMessageEvent::new(32, e.window, e.type_, data);
    let _ = conn.send_event(false, listens, EventMask::NO_EVENT, same);
    let _ = conn.flush();
}

/// Something is being dragged.
struct Haul {
    from: Window,
    since: Instant,
    /// Whether the island opens for it, once that is known.
    wanted: Option<bool>,
    /// The button was seen held down, and since when it no longer is.
    held: bool,
    loose: Option<Instant>,
}

/// It is above the window of the island.
struct Guest {
    from: Window,
    kinds: Vec<Atom>,
    good: bool,
    /// Above the island itself, as that was told.
    above: bool,
}

struct Net {
    board: Board,
    atoms: Atoms,
    island: Window,
    haul: Option<Haul>,
    guest: Option<Guest>,
    tell: fn(News),
}

impl Net {
    fn new(display: Option<&str>, island: Window, copies: bool) -> Option<Self> {
        let board = Board::new(display)?;
        let (conn, window) = (&board.conn, board.window);
        let atoms = Atoms::new(conn).ok()?.reply().ok()?;
        conn.xfixes_query_version(5, 0).ok()?.reply().ok()?;
        let all = SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE;
        conn.xfixes_select_selection_input(window, atoms.XdndSelection, all).ok()?;
        if copies {
            conn.xfixes_select_selection_input(window, board.atoms.CLIPBOARD, SelectionEventMask::SET_SELECTION_OWNER).ok()?;
        }
        conn.change_property32(PropMode::REPLACE, island, atoms.XdndAware, AtomEnum::ATOM, &[VERSION]).ok()?;
        conn.sync().ok()?;
        Some(Self { board, atoms, island, haul: None, guest: None, tell: |news| post(Told::Shelf(news)) })
    }

    fn listen(mut self, turn: u32) -> Option<()> {
        let wanted = || TURN.load(SeqCst) == turn;
        MOVES.store(self.atoms.XdndPosition, SeqCst);
        LEAVES.store(self.atoms.XdndLeave, SeqCst);
        if wanted() {
            LISTENS.store(self.board.window, SeqCst);
        }
        while wanted() {
            self.step()?;
        }
        Some(())
    }

    /// Waits for the next thing to happen. None when the line to X is cut.
    fn step(&mut self) -> Option<()> {
        let event = match (self.board.kept(), self.haul.is_some() || self.guest.is_some()) {
            (Some(event), _) => Some(event),
            // Nothing is looked at while nothing is dragged.
            (None, false) => Some(self.board.conn.wait_for_event().ok()?),
            (None, true) => {
                let until = Instant::now() + BEAT;
                let event = self.board.next(until);
                if event.is_none() && Instant::now() < until {
                    return None;
                }
                event
            }
        };
        match event {
            Some(Event::XfixesSelectionNotify(e)) if e.selection == self.atoms.XdndSelection => self.taken(e.owner),
            Some(Event::XfixesSelectionNotify(e)) if e.owner != x11rb::NONE => {
                if let Some((paths, cut)) = self.copied() {
                    (self.tell)(News::Copied(paths.into_iter().map(Thing::File).collect(), cut));
                }
            }
            Some(Event::ClientMessage(e)) if e.format == 32 => self.hear(e.type_, e.data.as_data32()),
            _ => {}
        }
        self.tick();
        Some(())
    }

    /// Whoever drags something has this selection from the start.
    fn taken(&mut self, owner: Window) {
        if owner == x11rb::NONE {
            if self.guest.is_none() {
                self.over();
            } else if let Some(haul) = &mut self.haul {
                // It may still be dropped, and else that was all.
                haul.held = true;
                haul.loose.get_or_insert_with(Instant::now);
            }
            return;
        }
        if self.haul.as_ref().is_some_and(|h| h.from == owner) || owner == OURS.load(SeqCst) {
            return;
        }
        // The one before did not say that it was over.
        self.over();
        self.haul = Some(Haul { from: owner, since: Instant::now(), wanted: None, held: false, loose: None });
    }

    fn tick(&mut self) {
        let Some(haul) = &mut self.haul else { return };
        let asked = self.board.conn.query_pointer(self.board.root).ok().and_then(|c| c.reply().ok());
        let down = asked.is_some_and(|p| p.mask.contains(KeyButMask::BUTTON1) || p.mask.contains(KeyButMask::BUTTON3));
        if down {
            (haul.held, haul.loose) = (true, None);
        } else if haul.held {
            haul.loose.get_or_insert_with(Instant::now);
        }
        let wait = if self.guest.is_some() { DROP } else { GONE };
        let done = match haul.loose {
            Some(at) => at.elapsed() > wait,
            None => !haul.held && self.guest.is_none() && haul.since.elapsed() > UNSEEN,
        };
        if done {
            self.guest = None;
            return self.over();
        }
        if haul.wanted.is_none() {
            let (from, since) = (haul.from, haul.since);
            let kinds = self.kinds(from);
            if !kinds.is_empty() || since.elapsed() > PATIENCE {
                self.learned(self.opens(&kinds));
            }
        }
    }

    /// The drag ended.
    fn over(&mut self) {
        if self.haul.take().is_some_and(|h| h.wanted == Some(true)) {
            (self.tell)(News::Over);
        }
    }

    /// It is known now what is dragged.
    fn learned(&mut self, wanted: bool) {
        let Some(haul) = &mut self.haul else { return };
        // A text is not wanted at first, but it is once it is above the island.
        if haul.wanted.is_none() || (wanted && haul.wanted == Some(false)) {
            haul.wanted = Some(wanted);
            if wanted {
                (self.tell)(News::Near);
            }
        }
    }

    /// What a window says that it drags.
    fn kinds(&self, from: Window) -> Vec<Atom> {
        let list = self.board.conn.get_property(false, from, self.atoms.XdndTypeList, AtomEnum::ATOM, 0, 1024);
        let list = list.ok().and_then(|c| c.reply().ok());
        let mut all: Vec<Atom> = list.and_then(|r| Some(r.value32()?.collect())).unwrap_or_default();
        if all.is_empty() {
            // It only has to be there for more than three.
            let short = Duration::from_millis(150);
            let told = self.board.ask(self.atoms.XdndSelection, self.board.atoms.TARGETS, x11rb::CURRENT_TIME, 1 << 16, short);
            all = atoms_in(&told.unwrap_or_default());
        }
        all.retain(|k| *k != x11rb::NONE && *k != self.board.atoms.TARGETS);
        all
    }

    /// The atom that X knows a kind by.
    fn atom(&self, kind: &str) -> Atom {
        let (a, b) = (&self.atoms, &self.board.atoms);
        match kind {
            URIS => b.URIS,
            MOZ => a.MOZ,
            "image/png" => b.PNG,
            "image/jpeg" => a.JPEG,
            "image/webp" => a.WEBP,
            "image/gif" => a.GIF,
            "UTF8_STRING" => b.UTF8_STRING,
            "TEXT" => b.TEXT,
            "text/plain" => a.PLAIN,
            "STRING" => AtomEnum::STRING.into(),
            _ => x11rb::NONE,
        }
    }

    /// Whether what is offered holds any of `wanted`.
    fn offers(&self, kinds: &[Atom], kind: &str) -> bool {
        let atom = self.atom(kind);
        atom != x11rb::NONE && kinds.contains(&atom)
    }

    /// Whether the island opens for what is offered as `kinds`.
    fn opens(&self, kinds: &[Atom]) -> bool {
        opens(|kind| self.offers(kinds, kind))
    }

    fn say(&self, to: Window, what: Atom, rest: [u32; 4]) {
        let [a, b, c, d] = rest;
        let message = ClientMessageEvent::new(32, to, what, [self.island, a, b, c, d]);
        let _ = self.board.conn.send_event(false, to, EventMask::NO_EVENT, message);
        let _ = self.board.conn.sync();
    }

    /// What the window of the island was told.
    fn hear(&mut self, what: Atom, data: [u32; 5]) {
        let from = data[0];
        let ours = |g: &Option<Guest>| g.as_ref().is_some_and(|g| g.from == from);
        if what == self.atoms.XdndEnter {
            let few = data[2..].iter().copied().filter(|k| *k != x11rb::NONE).collect();
            let kinds = if data[1] & 1 != 0 { self.kinds(from) } else { few };
            let good = from != OURS.load(SeqCst) && (self.opens(&kinds) || TEXTS.iter().any(|t| self.offers(&kinds, t)));
            self.guest = Some(Guest { from, kinds, good, above: false });
            if good {
                self.haul.get_or_insert(Haul { from, since: Instant::now(), wanted: None, held: false, loose: None });
                self.learned(true);
            }
        } else if what == self.atoms.XdndPosition {
            // Each one is waited for, also one that is not wanted.
            let good = self.guest.as_ref().is_some_and(|g| g.from == from && g.good) && data[1] == 1;
            self.above(good);
            let copy = if good { self.atoms.XdndActionCopy } else { x11rb::NONE };
            // Never a move, or the app it came from could delete the file. It
            // is to go on telling of every step, as the island changes its size.
            self.say(from, self.atoms.XdndStatus, [u32::from(good) | 2, 0, 0, copy]);
        } else if what == self.atoms.XdndLeave && ours(&self.guest) {
            self.above(false);
            self.guest = None;
            if let Some(haul) = &mut self.haul {
                haul.since = Instant::now();
            }
        } else if what == self.atoms.XdndDrop {
            let guest = self.guest.take().filter(|g| g.from == from && g.above);
            let things = guest.as_ref().map(|g| self.take(&g.kinds, data[2]).unwrap_or_default());
            let good = things.as_ref().is_some_and(|t| !t.is_empty());
            let copy = if good { self.atoms.XdndActionCopy } else { x11rb::NONE };
            self.say(from, self.atoms.XdndFinished, [good.into(), copy, 0, 0]);
            match things {
                Some(things) => {
                    self.haul = None;
                    (self.tell)(News::Dropped(things));
                    (self.tell)(News::Above(false));
                }
                None => self.over(),
            }
        }
    }

    fn above(&mut self, on: bool) {
        if let Some(guest) = self.guest.as_mut().filter(|g| g.above != on) {
            guest.above = on;
            (self.tell)(News::Above(on));
        }
    }

    /// Everything that was dropped.
    fn take(&self, kinds: &[Atom], time: u32) -> Option<Vec<Thing>> {
        let ask = |kind: &str| self.board.ask(self.atoms.XdndSelection, self.atom(kind), time, LARGE, ANSWER);
        taken(|kind| self.offers(kinds, kind), ask)
    }

    /// Files that were just copied elsewhere, and whether they were cut.
    fn copied(&self) -> Option<(Vec<PathBuf>, bool)> {
        let a = &self.board.atoms;
        let ask = |k: Atom| self.board.ask(a.CLIPBOARD, k, x11rb::CURRENT_TIME, 1 << 22, ANSWER);
        let kinds = atoms_in(&ask(a.TARGETS)?);
        let has = |k: Atom| kinds.contains(&k);
        if !has(a.URIS) || has(self.atoms.MINE) || has(a.SECRET) {
            return None;
        }
        let files = paths(&ask(a.URIS)?);
        let cut = (has(a.GNOME_FILES) && ask(a.GNOME_FILES)?.starts_with(b"cut")) || (has(a.KDE_FILES) && ask(a.KDE_FILES)?.starts_with(b"1"));
        (!files.is_empty()).then_some((files, cut))
    }
}

/// The names of what can be dragged.
const URIS: &str = "text/uri-list";
const MOZ: &str = "text/x-moz-url";
const PICTURES: [(&str, &str); 4] = [("image/png", "png"), ("image/jpeg", "jpg"), ("image/webp", "webp"), ("image/gif", "gif")];
/// Best first.
const TEXTS: [&str; 5] = ["text/plain;charset=utf-8", "UTF8_STRING", "TEXT", "text/plain", "STRING"];

/// Whether the island takes something offered as `kind`.
pub fn wants(kind: &str) -> bool {
    kind == URIS || kind == MOZ || PICTURES.iter().any(|p| p.0 == kind) || TEXTS.contains(&kind)
}

/// Whether the island opens for it. A text is dragged too often within one
/// app for that, and cells of a table are offered as a picture as well.
fn opens(has: impl Fn(&str) -> bool) -> bool {
    has(URIS) || has(MOZ) || (PICTURES.iter().any(|p| has(p.0)) && !TEXTS.iter().any(|t| has(t)))
}

/// Everything in what was dropped. `has` says which kinds it is offered as, and
/// `ask` gets one of them.
pub fn taken(has: impl Fn(&str) -> bool, ask: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<Thing>> {
    let ask = |kind: &str| has(kind).then(|| ask(kind)).flatten();
    let list = ask(URIS).unwrap_or_default();
    let files = paths(&list);
    if !files.is_empty() {
        return Some(files.into_iter().map(Thing::File).collect());
    }
    let link = ask(MOZ).and_then(|b| {
        // The address, and on the next line what it is called.
        let both = wide(&b);
        let mut lines = both.lines();
        Thing::link(lines.next()?, lines.next().unwrap_or_default())
    });
    let mut links: Vec<Thing> = link.into_iter().collect();
    if links.is_empty() {
        links = String::from_utf8_lossy(&list).lines().filter_map(|l| Thing::link(l, "")).collect();
    }
    let text = TEXTS.into_iter().find(|k| has(k));
    if text.is_none() || !links.is_empty() {
        for (kind, end) in PICTURES {
            if let Some(path) = ask(kind).filter(|b| !b.is_empty()).and_then(|b| parcel::put(&parcel::room()?, &called(&links, end), &b)) {
                return Some(vec![Thing::File(path)]);
            }
        }
    }
    if !links.is_empty() {
        return Some(links);
    }
    let bytes = ask(text?)?;
    // The oldest kind of text has a set of letters of its own.
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|b| *b as char).collect());
    let text: String = text.trim_end_matches('\0').chars().take(LONG).collect();
    if text.trim().is_empty() {
        return None;
    }
    Some(vec![Thing::link(&text, "").unwrap_or(Thing::Text(text))])
}

/// Tells the shelf what a drag of Wayland left on it.
pub fn landed(things: Option<Vec<Thing>>) {
    match things.filter(|t| !t.is_empty()) {
        Some(things) => {
            post(Told::Shelf(News::Dropped(things)));
            post(Told::Shelf(News::Above(false)));
        }
        None => post(Told::Shelf(News::Over)),
    }
}

/// What a picture without a name is saved as: like at the end of its address.
fn called(links: &[Thing], end: &str) -> String {
    let own = links.first().and_then(|l| if let Thing::Link { url, .. } = l { url.split(['?', '#']).next()?.rsplit('/').next() } else { None });
    let stem = own.and_then(|n| n.rsplit_once('.')).map(|(stem, _)| String::from_utf8_lossy(&decoded(stem)).into_owned());
    let stem = stem.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| tr("Picture").into());
    parcel::safe(&format!("{stem}.{end}"))
}

fn atoms_in(bytes: &[u8]) -> Vec<Atom> {
    bytes.as_chunks::<4>().0.iter().map(|b| u32::from_ne_bytes(*b)).collect()
}

fn wide(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_ne_bytes(*b)).take_while(|u| *u != 0).collect();
    String::from_utf16_lossy(&units)
}

fn decoded(text: &str) -> Vec<u8> {
    let (bytes, mut out, mut at) = (text.as_bytes(), vec![], 0);
    while let Some(b) = bytes.get(at) {
        let code = bytes.get(at + 1..at + 3).filter(|_| *b == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(code.unwrap_or(*b));
        at += if code.is_some() { 3 } else { 1 };
    }
    out
}

/// The files in a list of addresses. Those on another computer are not.
fn paths(list: &[u8]) -> Vec<PathBuf> {
    let own = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let file = |line: &str| {
        let rest = line.trim().strip_prefix("file://")?;
        let (host, path) = rest.split_at(rest.find('/')?);
        let here = host.is_empty() || host == "localhost" || host == own.trim();
        let bytes = decoded(path);
        (here && !bytes.contains(&0)).then(|| PathBuf::from(OsString::from_vec(bytes)))
    };
    String::from_utf8_lossy(list).lines().filter_map(file).collect()
}

/// The address of a file, the way file managers want to hear it.
pub fn address(path: &Path) -> String {
    let mut uri = String::from("file://");
    for b in path.as_os_str().as_bytes() {
        match b {
            b'/' | b'-' | b'_' | b'.' | b'~' | b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => uri.push(*b as char),
            _ => uri += &format!("%{b:02X}"),
        }
    }
    uri
}

// Handing things out.

/// All of these in every way another app may want them.
pub fn offer(board: &Board, things: &[Thing]) -> Option<Vec<(Atom, Vec<u8>)>> {
    let a = &board.atoms;
    let atom = |name: &str| match name {
        URIS => Some(a.URIS),
        MOZ => Some(Atoms::new(&board.conn).ok()?.reply().ok()?.MOZ),
        "TEXT" => Some(a.TEXT),
        _ => Some(a.UTF8_STRING),
    };
    kinds(things)?.into_iter().map(|(name, bytes)| Some((atom(name)?, bytes))).collect()
}

/// The same by the names of the kinds.
pub fn kinds(things: &[Thing]) -> Option<Vec<(&'static str, Vec<u8>)>> {
    if things.iter().any(|t| t.path().is_some()) {
        let list: String = parcel::files(things)?.iter().map(|p| address(p) + "\r\n").collect();
        return Some(vec![(URIS, list.into_bytes())]);
    }
    let mut all = vec![];
    let links: Vec<(&String, &String)> = things.iter().filter_map(|t| if let Thing::Link { url, title } = t { Some((url, title)) } else { None }).collect();
    if links.len() == things.len() {
        all.push((URIS, links.iter().map(|l| format!("{}\r\n", l.0)).collect::<String>().into_bytes()));
        if let [(url, title)] = links[..] {
            let title = if title.is_empty() { url } else { title };
            all.push((MOZ, format!("{url}\n{title}").encode_utf16().flat_map(u16::to_ne_bytes).collect()));
        }
    }
    let text = things.iter().map(Thing::text).collect::<Vec<_>>().join("\n");
    all.extend(["UTF8_STRING", "TEXT"].map(|kind| (kind, text.clone().into_bytes())));
    Some(all)
}

/// Copies them, for Ctrl+V in another app.
pub fn copy(things: &[Thing]) -> Result<()> {
    let things = things.to_vec();
    std::thread::spawn(move || {
        let board = Board::new(None)?;
        let all = copies(&board, &things)?;
        board.hold(&all.iter().map(|o| (o.0, &o.1[..])).collect::<Vec<_>>())
    });
    Ok(())
}

fn copies(board: &Board, things: &[Thing]) -> Option<Vec<(Atom, Vec<u8>)>> {
    let mut all = offer(board, things)?;
    if things.iter().any(|t| t.path().is_some()) {
        // File managers want to hear that they are not cut.
        let list = String::from_utf8_lossy(&all[0].1).replace("\r\n", "\n");
        all.push((board.atoms.GNOME_FILES, format!("copy\n{}", list.trim_end()).into_bytes()));
    }
    all.push((Atoms::new(&board.conn).ok()?.reply().ok()?.MINE, vec![1]));
    Some(all)
}

/// Opens a file with the app that is for it, and a link in the browser.
pub fn open(what: &Thing) {
    match what {
        Thing::File(path) => crate::launch::web(&address(path)),
        Thing::Link { url, .. } => crate::launch::web(url),
        Thing::Text(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::clips::os::screen::Screen;
    use std::cell::RefCell;
    use x11rb::protocol::xtest::ConnectionExt as _;

    thread_local!(static HEARD: RefCell<Vec<String>> = const { RefCell::new(vec![]) });

    fn note(news: News) {
        let text = match news {
            News::Near => "near".into(),
            News::Over => "over".into(),
            News::Above(on) => format!("above {on}"),
            News::Dropped(all) => format!("dropped {}", all.iter().map(Thing::text).collect::<Vec<_>>().join(" ")),
            News::Copied(all, cut) => format!("copied {} {cut}", all.iter().map(Thing::text).collect::<Vec<_>>().join(" ")),
            _ => "other".into(),
        };
        HEARD.with_borrow_mut(|h| h.push(text));
    }

    /// An island at the top left, and what it hears.
    struct Island {
        net: Net,
        board: Board,
    }

    impl Island {
        fn new(screen: &Screen, copies: bool) -> Self {
            let board = Board::new(Some(&screen.1)).unwrap();
            let window = board.conn.generate_id().unwrap();
            let plain = CreateWindowAux::new().override_redirect(1);
            board.conn.create_window(0, window, board.root, 0, 0, 200, 200, 0, WindowClass::INPUT_OUTPUT, 0, &plain).unwrap();
            board.conn.map_window(window).unwrap();
            board.conn.sync().unwrap();
            let mut net = Net::new(Some(&screen.1), window, copies).unwrap();
            net.tell = note;
            HEARD.take();
            Self { net, board }
        }

        /// Goes on until that was heard, which is all there was.
        fn until(&mut self, last: &str) -> Vec<String> {
            let start = Instant::now();
            while HEARD.with_borrow(|h| h.last().is_none_or(|l| l != last)) {
                assert!(start.elapsed() < Duration::from_secs(12), "{last}: {:?}", HEARD.take());
                while let Ok(Some(event)) = self.board.conn.poll_for_event() {
                    // Only the left half of the window is the island.
                    if let Event::ClientMessage(e) = event {
                        let mut data = e.data.as_data32();
                        if e.type_ == self.net.atoms.XdndPosition {
                            data[1] = u32::from(data[2] >> 16 < 100);
                        }
                        self.net.hear(e.type_, data);
                    }
                }
                // Sees what comes without waiting for it for good.
                self.net.haul.is_some().then(|| self.net.step().unwrap());
                if let Some(Event::XfixesSelectionNotify(e)) = self.net.board.next(Instant::now() + Duration::from_millis(5)) {
                    if e.selection == self.net.atoms.XdndSelection {
                        self.net.taken(e.owner);
                    } else if let Some((paths, cut)) = self.net.copied() {
                        note(News::Copied(paths.into_iter().map(Thing::File).collect(), cut));
                    }
                }
            }
            HEARD.take()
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

    /// Drags these as another app would, from the right of the island.
    fn drag(screen: &Screen, things: Vec<Thing>) -> std::thread::JoinHandle<bool> {
        let name = screen.1.clone();
        std::thread::spawn(move || crate::drag::carry(Some(&name), &things).unwrap())
    }

    #[test]
    fn it_opens_for_a_file_and_keeps_it_once_dropped() {
        let Some(screen) = Screen::new() else { return };
        let mut island = Island::new(&screen, false);
        island.point(500, 300);
        island.button(true);
        let file = Thing::File("/tmp/a b\u{1794}.txt".into());
        let done = drag(&screen, vec![file.clone(), Thing::File("/tmp/c".into())]);
        assert_eq!(island.until("near"), ["near"]);
        island.point(50, 50);
        assert_eq!(island.until("above true"), ["above true"]);
        // Beside the island, but within its window.
        island.point(150, 50);
        assert_eq!(island.until("above false"), ["above false"]);
        island.point(50, 60);
        assert_eq!(island.until("above true"), ["above true"]);
        island.button(false);
        assert_eq!(island.until("above false"), ["dropped /tmp/a b\u{1794}.txt /tmp/c", "above false"]);
        assert!(done.join().unwrap());
    }

    #[test]
    fn it_closes_when_a_file_goes_elsewhere_and_waits_for_a_text() {
        let Some(screen) = Screen::new() else { return };
        let mut island = Island::new(&screen, false);
        island.point(500, 300);
        island.button(true);
        let done = drag(&screen, vec![Thing::link("https://a.com/", "A").unwrap()]);
        assert_eq!(island.until("near"), ["near"]);
        island.button(false);
        assert_eq!(island.until("over"), ["over"]);
        assert!(!done.join().unwrap());
        // It opens for a text only once that is on it.
        island.button(true);
        let done = drag(&screen, vec![Thing::Text("some words".into())]);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(400) {
            if let Some(Event::XfixesSelectionNotify(e)) = island.net.board.next(start + Duration::from_millis(400)) {
                island.net.taken(e.owner);
            }
            island.net.tick();
        }
        assert!(HEARD.take().is_empty());
        island.point(50, 50);
        assert_eq!(island.until("above true"), ["near", "above true"]);
        island.button(false);
        assert_eq!(island.until("above false"), ["dropped some words", "above false"]);
        assert!(done.join().unwrap());
    }

    #[test]
    fn a_link_keeps_its_title() {
        let Some(screen) = Screen::new() else { return };
        let island = Island::new(&screen, false);
        let board = Board::new(Some(&screen.1)).unwrap();
        let link = Thing::link("https://a.com/x?y=\u{e9}", "A page").unwrap();
        let all = offer(&board, &[link.clone()]).unwrap();
        board.conn.set_selection_owner(board.window, island.net.atoms.XdndSelection, x11rb::CURRENT_TIME).unwrap();
        board.conn.sync().unwrap();
        let kinds: Vec<Atom> = all.iter().map(|o| o.0).collect();
        std::thread::spawn(move || {
            let all: Vec<(Atom, &[u8])> = all.iter().map(|o| (o.0, &o.1[..])).collect();
            while let Ok(event) = board.conn.wait_for_event() {
                if let Event::SelectionRequest(e) = event {
                    board.answer(&all, &e).unwrap();
                }
            }
        });
        assert!(island.net.opens(&kinds));
        assert_eq!(island.net.take(&kinds, x11rb::CURRENT_TIME), Some(vec![link]));
    }

    #[test]
    fn copied_files_are_told_but_not_its_own() {
        let Some(screen) = Screen::new() else { return };
        let mut island = Island::new(&screen, true);
        let copy = |mark: Option<&'static str>, own: bool| {
            let board = Board::new(Some(&screen.1)).unwrap();
            std::thread::spawn(move || {
                let mut all = copies(&board, &[Thing::File("/tmp/x".into())]).unwrap();
                if let Some(mark) = mark {
                    all[1].1 = format!("{mark}\nfile:///tmp/x").into_bytes();
                }
                if !own {
                    all.pop();
                }
                board.hold(&all.iter().map(|o| (o.0, &o.1[..])).collect::<Vec<_>>())
            });
        };
        copy(None, true);
        std::thread::sleep(Duration::from_millis(200));
        copy(None, false);
        assert_eq!(island.until("copied /tmp/x false"), ["copied /tmp/x false"]);
        copy(Some("cut"), false);
        assert_eq!(island.until("copied /tmp/x true"), ["copied /tmp/x true"]);
    }

    #[test]
    fn addresses_of_files_go_out_and_come_back() {
        for path in ["/a b/c%d.txt", "/\u{1794}/#x?", "/plain"] {
            assert_eq!(paths(format!("# note\r\n{}\r\n", address(Path::new(path))).as_bytes()), [PathBuf::from(path)]);
        }
        assert_eq!(paths(b"file://localhost/a\nfile:///b%2"), [PathBuf::from("/a"), PathBuf::from("/b%2")]);
        assert!(paths(b"file://elsewhere.example/a\nhttps://a.com\nfile:///a%00b\nfile://").is_empty());
        let link = |url| vec![Thing::link(url, "").unwrap()];
        assert_eq!(called(&link("https://a.com/b/cat%20one.jpeg?w=3"), "png"), "cat one.png");
        assert_eq!(called(&link("https://a.com/x%2F..%2Fy.png"), "png"), "y.png");
        assert_eq!(called(&link("https://a.com/"), "gif"), "Picture.gif");
    }
}
