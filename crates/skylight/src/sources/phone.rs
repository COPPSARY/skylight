//! Files from a phone on the same network. While the user wants it, and only
//! then, the island hands the browser of the phone a page and takes files from
//! it. The phone gets there by a code it scans from the card, and is let in by
//! a click. Nothing goes over the internet.
//!
//! The code holds a key, behind the `#` of the address, which a browser never
//! sends. The page signs all it asks for with what it makes of the key, so the
//! network only ever sees signatures. What is sent is not encrypted, though.

use super::voice::{chance, sha256};
use super::{parcel, post, Event};
use crate::i18n::tr;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod http;
#[cfg(not(windows))]
mod unix;
#[cfg_attr(windows, path = "../windows/sources/phone.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/phone.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/phone.rs")]
mod os;

/// The first port that is tried, and how many after it.
const PORT: u16 = 47810;
const PORTS: u16 = 10;
/// Phones open several connections at once, but never this many.
const GUESTS: usize = 16;
/// And from one address, so that no other device can keep the phone out.
const EACH: usize = 8;
/// The most that comes in one piece, and what of it is in memory at a time.
const PIECE: u64 = 64 << 20;
const BUFFER: usize = 64 * 1024;
/// Room that is left on the disk.
const SPARE: u64 = 200 << 20;
/// It ends by itself after this long without anything moving, and sooner while
/// no phone was let in.
const IDLE: Duration = Duration::from_secs(10 * 60);
const ALONE: Duration = Duration::from_secs(5 * 60);
/// How long it waits before it looks for the next connection, and while they
/// come one after another.
const LOOK: Duration = Duration::from_millis(120);
const QUICK: Duration = Duration::from_millis(4);
/// With nothing more after so long, all is there.
const DONE: Duration = Duration::from_secs(5);
/// Nothing came for this long: the phone sleeps, or the network is gone.
const STILL: Duration = Duration::from_millis(2500);
/// A file of which nothing came for so long is not waited for.
const GIVEN_UP: Duration = Duration::from_secs(20);
/// How long phones still hear that it is over, once it is.
const BYE: Duration = Duration::from_millis(if cfg!(test) { 3000 } else { 4000 });
/// How much a phone sends to try how fast the connection is, and from where on it
/// counts, as every connection starts slowly.
const TRIAL: u64 = 4 << 20;
const WARM: u64 = 1 << 20;
/// How often the card hears of a file on its way.
const TELL: Duration = Duration::from_millis(250);
/// Longest name of a file, in bytes, with room for what is added to it.
const NAME: usize = 200;
/// Most files of one phone that are not finished.
const OPEN: usize = 200;

const PAGE: &str = include_str!("phone/page.html");
const GUARD: &str = "Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
                     connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n";

/// A file on its way.
#[derive(Clone, Debug, PartialEq)]
pub struct Moving {
    pub name: String,
    pub done: u64,
    pub size: u64,
    /// Bytes a second, 0 while that is not known yet, or none if nothing comes.
    pub speed: Option<u64>,
}

/// What the card shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// It takes a moment.
    Starting,
    /// The system has to be told to let phones in. Whether that was turned down.
    Closed(bool),
    /// The system asks the user about it.
    Asking,
    /// The address to scan.
    Code(String),
    /// A phone wants in: its name, and the number it shows as well.
    Knock(String, String),
    /// It was let in, what it sends, and how many bytes a second came last.
    In(String, Option<Moving>, Option<u64>),
    Trouble(&'static str),
    /// It ended by itself.
    Over,
}

pub enum News {
    Stage(Stage),
    /// A file is there, all of it.
    Arrived(PathBuf),
    /// All that this phone had to send for now is there: its name, and how many files.
    All(String, usize),
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// HMAC with SHA-256.
fn sign(key: &[u8], text: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    let short = if key.len() > 64 { sha256(key).to_vec() } else { key.to_vec() };
    block.iter_mut().zip(&short).for_each(|(b, k)| *b = *k);
    let with = |pad: u8, text: &[u8]| sha256(&[&block.map(|b| b ^ pad)[..], text].concat());
    with(0x5c, &with(0x36, text))
}

/// Takes as long for any two of the same length.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |odd, (a, b)| odd | (a ^ b)) == 0
}

/// Numbers that were used. Each counts once, and they may come a little out of order.
#[derive(Default)]
struct Once {
    top: u64,
    used: HashSet<u64>,
}

impl Once {
    const LATE: u64 = 60_000;

    fn fresh(&mut self, n: u64) -> bool {
        if n.saturating_add(Self::LATE) < self.top || !self.used.insert(n) {
            return false;
        }
        self.top = self.top.max(n);
        if self.used.len() > 4096 {
            let from = self.top.saturating_sub(Self::LATE);
            self.used.retain(|n| *n >= from);
        }
        true
    }
}

/// The phone that used the code.
struct Guest {
    device: String,
    name: String,
    key: [u8; 32],
    welcome: bool,
    once: Once,
}

/// How fast it goes, evened out over about two seconds.
#[derive(Default)]
struct Pace {
    since: Option<Instant>,
    bytes: u64,
    speed: f64,
}

impl Pace {
    fn add(&mut self, bytes: u64) {
        self.bytes += bytes;
    }

    fn tell(&mut self, now: Instant) -> u64 {
        let Some(since) = self.since.replace(now) else {
            self.bytes = 0;
            return 0;
        };
        let time = now.saturating_duration_since(since).as_secs_f64();
        if time > STILL.as_secs_f64() {
            // It starts anew after a rest.
            (self.bytes, self.speed) = (0, 0.0);
        } else if time > 0.0 {
            let speed = std::mem::take(&mut self.bytes) as f64 / time;
            let part = if self.speed > 0.0 { 1.0 - (-time / 0.7).exp() } else { 1.0 };
            self.speed += (speed - self.speed) * part;
        }
        self.speed as u64
    }
}

struct Upload {
    id: u64,
    name: String,
    size: u64,
    path: PathBuf,
    have: u64,
    /// Whoever writes has the last one of these. An older connection, which may
    /// not have noticed that it is dead, has to stop.
    turn: u64,
    /// When something of it came last.
    last: Instant,
    file: File,
}

struct Inner {
    guest: Option<Guest>,
    files: Vec<Arc<Mutex<Upload>>>,
    /// Where those went that are finished, by what they were called before. The
    /// phone asks again if it did not hear of it.
    there: HashMap<PathBuf, PathBuf>,
    next: u64,
    /// When something last happened, and when the card last heard of it.
    last: Instant,
    told: Option<Instant>,
    /// Which files came since the user last heard of it. The phone may send one
    /// again.
    fresh: HashSet<PathBuf>,
    pace: Pace,
    /// Bytes a second, as they came last.
    speed: Option<u64>,
    /// The file that comes in now, as the card knows it.
    moving: Option<Moving>,
}

struct Session {
    key: [u8; 16],
    /// Where the next file goes.
    folder: Mutex<PathBuf>,
    tell: Box<dyn Fn(News) + Send + Sync>,
    on: AtomicBool,
    /// Where those come from that are answered now.
    busy: Mutex<Vec<IpAddr>>,
    inner: Mutex<Inner>,
}

type Reply = (u16, Value);

fn no(status: u16) -> Reply {
    (status, json!({}))
}

/// How long the name of a phone may be.
const LETTERS: usize = 28;

/// The name that was typed on a phone, without what could make it look like something else.
fn clean(said: &str) -> Option<String> {
    let odd = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let plain: String = said.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !odd(*c)).collect();
    let short: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LETTERS).collect();
    Some(short.trim_end().to_string()).filter(|s| !s.is_empty())
}

/// What a phone is, for one without a name.
fn kind(agent: &str) -> &'static str {
    match agent {
        a if a.contains("iPhone") => "iPhone",
        a if a.contains("iPad") => "iPad",
        a if a.contains("Android") => "Android",
        _ => tr("A device"),
    }
}

/// A name that fits on every system, with its end.
fn short(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    // Looked for first, as the name may be cut below.
    let end = last.rfind('.').map(|at| parcel::safe(&format!("x{}", &last[at..]))).unwrap_or_default();
    let end = end.strip_prefix('x').filter(|e| e.len() <= 20).unwrap_or_default();
    let name = parcel::safe(name);
    if name.len() <= NAME && name.ends_with(end) {
        return name;
    }
    let mut stem = String::new();
    for c in name.chars() {
        if stem.len() + c.len_utf8() + end.len() > NAME {
            break;
        }
        stem.push(c);
    }
    stem + end
}

impl Session {
    fn new(key: [u8; 16], folder: PathBuf, tell: Box<dyn Fn(News) + Send + Sync>) -> Arc<Self> {
        let inner = Inner { guest: None, files: vec![], there: HashMap::new(), next: 0, last: Instant::now(), told: None, fresh: HashSet::new(), pace: Pace::default(), speed: None, moving: None };
        Arc::new(Self { key, folder: Mutex::new(folder), tell, on: AtomicBool::new(true), busy: Mutex::default(), inner: Mutex::new(inner) })
    }

    fn on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    fn stage(&self, stage: Stage) {
        // Whoever ended it has shown something else by now.
        if self.on() {
            (self.tell)(News::Stage(stage));
        }
    }

    /// How it is with the phone that was let in.
    fn inside(inner: &Inner) -> Stage {
        Stage::In(inner.guest.as_ref().map(|g| g.name.clone()).unwrap_or_default(), inner.moving.clone(), inner.speed)
    }

    /// Answers phones until it is over.
    fn run(self: &Arc<Self>, listener: &TcpListener) {
        if listener.set_nonblocking(true).is_err() {
            return self.end(Stage::Trouble(tr("The connection could not be opened")));
        }
        let mut came = None::<Instant>;
        while self.on() {
            match listener.accept() {
                Ok((stream, from)) => {
                    came = Some(Instant::now());
                    self.welcome(stream, from.ip());
                }
                Err(_) => {
                    let busy = !lock(&self.busy).is_empty() || came.is_some_and(|c| c.elapsed() < LOOK * 2);
                    std::thread::sleep(if busy { QUICK } else { LOOK });
                }
            }
            let (idle, welcome) = {
                let inner = lock(&self.inner);
                (inner.last.elapsed(), inner.guest.as_ref().is_some_and(|g| g.welcome))
            };
            self.still();
            // The page says when it is done, unless it was closed right then.
            if idle > DONE {
                self.all(GIVEN_UP);
            }
            if idle > if welcome { IDLE } else { ALONE } {
                self.end(Stage::Over);
            }
        }
        // The page asks every few seconds. Without an answer it could not tell this
        // from a network that is gone.
        let end = Instant::now() + BYE;
        while Instant::now() < end {
            match listener.accept() {
                Ok((stream, from)) => self.welcome(stream, from.ip()),
                Err(_) => std::thread::sleep(LOOK / 4),
            }
        }
    }

    /// Says so when a file stands still, instead of a speed that is not true any more.
    fn still(&self) {
        let mut inner = lock(&self.inner);
        if inner.last.elapsed() < STILL || inner.files.is_empty() {
            return;
        }
        let Some(moving) = inner.moving.as_mut().filter(|m| m.speed.is_some()) else { return };
        moving.speed = None;
        let stage = Self::inside(&inner);
        drop(inner);
        self.stage(stage);
    }

    /// Tells once that all files are there, unless one is still on its way. One of
    /// which nothing came for `wait` was given up, as when the page was closed.
    fn all(&self, wait: Duration) {
        let mut inner = lock(&self.inner);
        if !inner.fresh.is_empty() && inner.files.iter().all(|f| lock(f).last.elapsed() > wait) {
            let many = std::mem::take(&mut inner.fresh).len();
            let name = inner.guest.as_ref().map(|g| g.name.clone()).unwrap_or_default();
            drop(inner);
            (self.tell)(News::All(name, many));
        }
    }

    fn end(&self, stage: Stage) {
        self.stage(stage);
        self.on.store(false, Ordering::Relaxed);
    }

    fn welcome(self: &Arc<Self>, stream: TcpStream, from: IpAddr) {
        if stream.set_nonblocking(false).is_err() {
            return;
        }
        {
            let mut busy = lock(&self.busy);
            if busy.len() >= GUESTS || busy.iter().filter(|b| **b == from).count() >= EACH {
                return;
            }
            busy.push(from);
        }
        let me = self.clone();
        let begun = std::thread::Builder::new().name("phone-file".into()).spawn(move || {
            me.serve(&stream);
            me.left(from);
        });
        if begun.is_err() {
            self.left(from);
        }
    }

    fn left(&self, from: IpAddr) {
        let mut busy = lock(&self.busy);
        if let Some(at) = busy.iter().position(|b| *b == from) {
            busy.swap_remove(at);
        }
    }

    fn serve(&self, stream: &TcpStream) {
        let Some((head, mut body)) = http::read(stream) else { return };
        match (head.method.as_str(), head.path.as_str()) {
            ("GET", "/") => http::answer(stream, 200, "text/html; charset=utf-8", GUARD, page().as_bytes()),
            _ => {
                let (status, said) = self.reply(&head, &mut body);
                http::answer(stream, status, "application/json", "", said.to_string().as_bytes());
            }
        }
    }

    fn reply(&self, head: &http::Head, body: &mut http::Body) -> Reply {
        let part = matches!(head.path.as_str(), "/part" | "/speed");
        let small = if part { None } else { body.all() };
        if !part && small.is_none() {
            return no(400);
        }
        // So the page says that it is over.
        if !self.on() {
            return no(403);
        }
        let text = small.unwrap_or_default();
        let said = || serde_json::from_slice::<Value>(&text).ok().filter(Value::is_object);
        // A piece of a file is not part of what is signed, only how long it is.
        let hash = if part { "-".into() } else { hex(&sha256(&text)) };
        if head.path == "/hello" {
            return said().map_or(no(400), |v| self.hello(head, &hash, &v));
        }
        let Some(welcome) = self.knows(head, &hash) else { return no(403) };
        match (head.method.as_str(), head.path.as_str()) {
            ("GET", "/state") => (200, json!({ "in": welcome, "speed": lock(&self.inner).speed.filter(|_| welcome) })),
            ("POST", "/name") => said().map_or(no(400), |v| self.rename(&v)),
            _ if !welcome => no(403),
            ("POST", "/start") => said().map_or(no(400), |v| self.start(&v)),
            ("POST", "/done") => self.done(head),
            ("GET", "/have") => self.upload(head).map_or(no(404), |f| (200, json!({ "have": lock(&f).have }))),
            ("POST", "/all") => {
                self.all(STILL);
                (200, json!({}))
            }
            ("PUT", "/part") => self.part(head, body),
            ("PUT", "/speed") => self.speed(head, body),
            _ => no(404),
        }
    }

    /// Whether this was signed with `key`, and the number that is in it.
    fn signed(key: &[u8], head: &http::Head, hash: &str) -> Option<u64> {
        let (n, sum) = head.sign.split_once('.')?;
        let text = format!("{} {}?{}\n{n}\n{}\n{hash}", head.method, head.path, head.query, head.long);
        same(hex(&sign(key, text.as_bytes())).as_bytes(), sum.as_bytes()).then(|| n.parse().ok())?
    }

    /// The first phone with the code asks to come in. No other one can after it.
    fn hello(&self, head: &http::Head, hash: &str, said: &Value) -> Reply {
        let device = said["device"].as_str().filter(|d| d.len() == 32 && d.bytes().all(|b| b.is_ascii_hexdigit()));
        let (Some(device), Some(_)) = (device, Self::signed(&self.key, head, hash)) else { return no(403) };
        let mut inner = lock(&self.inner);
        if let Some(guest) = &inner.guest {
            // The same one again, after the page was loaded anew.
            return if guest.device == device { (200, json!({ "in": guest.welcome, "name": guest.name })) } else { no(403) };
        }
        // No phone tells a page its name, nor anybody on the network. Its owner does.
        let name = said["name"].as_str().and_then(clean).unwrap_or_else(|| kind(&head.agent).into());
        let key = sign(&self.key, format!("phone {device}").as_bytes());
        let digits = digits(&key);
        inner.guest = Some(Guest { device: device.into(), name: name.clone(), key, welcome: false, once: Once::default() });
        inner.last = Instant::now();
        drop(inner);
        self.stage(Stage::Knock(name.clone(), digits));
        (200, json!({ "in": false, "name": name }))
    }

    /// Its owner calls it something else.
    fn rename(&self, said: &Value) -> Reply {
        let Some(name) = said["name"].as_str().and_then(clean) else { return no(400) };
        let mut inner = lock(&self.inner);
        let Some(guest) = inner.guest.as_mut() else { return no(403) };
        let new = std::mem::replace(&mut guest.name, name.clone()) != name;
        let knock = (!guest.welcome).then(|| Stage::Knock(name.clone(), digits(&guest.key)));
        let stage = knock.unwrap_or_else(|| Self::inside(&inner));
        drop(inner);
        if new {
            self.stage(stage);
        }
        (200, json!({ "name": name }))
    }

    /// None if it is not from the phone that used the code, or came before.
    /// Otherwise whether that was let in.
    fn knows(&self, head: &http::Head, hash: &str) -> Option<bool> {
        let mut inner = lock(&self.inner);
        let guest = inner.guest.as_mut()?;
        let n = Self::signed(&guest.key, head, hash)?;
        guest.once.fresh(n).then_some(guest.welcome && self.on())
    }

    fn let_in(&self) {
        let mut inner = lock(&self.inner);
        inner.last = Instant::now();
        let Some(guest) = &mut inner.guest else { return };
        guest.welcome = true;
        let stage = Self::inside(&inner);
        drop(inner);
        self.stage(stage);
    }

    /// The phone sends something that is not kept, to see how fast that goes.
    fn speed(&self, head: &http::Head, body: &mut http::Body) -> Reply {
        if head.long > TRIAL {
            return no(400);
        }
        let (mut buffer, mut had, mut warm) = (vec![0; BUFFER], 0, None);
        while let Some(n) = body.read(&mut buffer).ok().filter(|n| *n > 0) {
            had += n as u64;
            if had >= WARM && warm.is_none() {
                warm = Some((Instant::now(), had));
            }
        }
        let mut inner = lock(&self.inner);
        inner.last = Instant::now();
        if let Some((since, from)) = warm.filter(|w| had == head.long && had > w.1) {
            inner.speed = Some(((had - from) as f64 / since.elapsed().as_secs_f64().max(0.001)) as u64);
        }
        let stage = Self::inside(&inner);
        drop(inner);
        self.stage(stage);
        (200, json!({}))
    }

    /// Tells the card how far a file is, though not each time.
    fn moved(&self, mut moving: Option<Moving>, bytes: u64) {
        let mut inner = lock(&self.inner);
        inner.last = Instant::now();
        inner.pace.add(bytes);
        if moving.is_some() && inner.told.is_some_and(|t| t.elapsed() < TELL) {
            return;
        }
        inner.told = moving.is_some().then(Instant::now);
        if let Some(moving) = &mut moving {
            let speed = inner.pace.tell(Instant::now());
            if speed > 0 {
                inner.speed = Some(speed);
            }
            moving.speed = Some(inner.speed.unwrap_or(0));
        }
        inner.moving = moving;
        let stage = Self::inside(&inner);
        drop(inner);
        self.stage(stage);
    }

    /// A file is about to come. Tells how much of it is here from before.
    fn start(&self, said: &Value) -> Reply {
        let (Some(name), Some(size)) = (said["name"].as_str(), said["size"].as_u64()) else { return no(400) };
        let (name, date) = (short(name), said["date"].as_u64().unwrap_or(0));
        // The same file has the same one again, also another day.
        let mark = hex(&sha256(format!("{name}\n{size}\n{date}").as_bytes())[..4]);
        let folder = lock(&self.folder).clone();
        let path = folder.join(format!("{name}.{mark}.part"));
        let mut inner = lock(&self.inner);
        if let Some(to) = inner.there.get(&path).filter(|p| p.exists()).cloned() {
            // It may have been taken off the shelf since.
            inner.fresh.insert(to.clone());
            inner.last = Instant::now();
            drop(inner);
            (self.tell)(News::Arrived(to));
            return (200, json!({ "id": 0, "have": size, "there": true }));
        }
        for file in &inner.files {
            let mut file = lock(file);
            if file.path == path {
                file.turn += 1;
                file.last = Instant::now();
                return (200, json!({ "id": file.id, "have": file.have }));
            }
        }
        if inner.files.len() >= OPEN {
            return no(400);
        }
        if std::fs::create_dir_all(&folder).is_err() {
            return no(503);
        }
        let Ok((file, have)) = resume(&path, size) else { return no(503) };
        if os::free(&folder).is_some_and(|free| free < (size - have).saturating_add(SPARE)) {
            drop(file);
            if have == 0 {
                let _ = std::fs::remove_file(&path);
            }
            return no(507);
        }
        inner.next += 1;
        let id = inner.next;
        inner.files.push(Arc::new(Mutex::new(Upload { id, name, size, path, have, turn: 0, last: Instant::now(), file })));
        inner.last = Instant::now();
        (200, json!({ "id": id, "have": have }))
    }

    fn upload(&self, head: &http::Head) -> Option<Arc<Mutex<Upload>>> {
        let id = head.number("id")?;
        lock(&self.inner).files.iter().find(|f| lock(f).id == id).cloned()
    }

    /// Writes a piece of a file as it comes, with never more than a little of
    /// it in memory.
    fn part(&self, head: &http::Head, body: &mut http::Body) -> Reply {
        let (Some(file), Some(at)) = (self.upload(head), head.number("at")) else { return no(404) };
        let turn = {
            let mut file = lock(&file);
            let fits = at.checked_add(head.long).is_some_and(|end| end <= file.size);
            if at != file.have || !fits || head.long > PIECE {
                return (409, json!({ "have": file.have }));
            }
            file.turn += 1;
            file.turn
        };
        let mut buffer = vec![0; BUFFER];
        loop {
            let n = body.read(&mut buffer).unwrap_or(0);
            let mut file = lock(&file);
            if !self.on() || file.turn != turn {
                return no(403);
            }
            let Some(got) = buffer.get(..n).filter(|g| !g.is_empty()) else {
                return (200, json!({ "have": file.have }));
            };
            if file.file.write_all(got).is_err() {
                // Some of it may be there. What counts is what was told.
                let have = file.have;
                let _ = file.file.set_len(have).and_then(|()| file.file.seek(SeekFrom::Start(have)));
                return no(507);
            }
            file.have += n as u64;
            file.last = Instant::now();
            let moving = Moving { name: file.name.clone(), done: file.have, size: file.size, speed: None };
            drop(file);
            self.moved(Some(moving), n as u64);
        }
    }

    /// All of a file came. Only now it gets its name.
    fn done(&self, head: &http::Head) -> Reply {
        let Some(upload) = self.upload(head) else { return no(404) };
        let (id, name, path) = {
            let mut file = lock(&upload);
            if file.have != file.size {
                return (409, json!({ "have": file.have }));
            }
            // Nobody writes to it any more.
            file.turn += 1;
            (file.id, file.name.clone(), file.path.clone())
        };
        lock(&self.inner).files.retain(|f| lock(f).id != id);
        // Windows does not rename what is open.
        drop(upload);
        os::mark(&path);
        // Beside it, also when another folder was chosen since.
        let folder = path.parent().unwrap_or(&path);
        let Some((to, place)) = parcel::free(folder, &name) else { return no(503) };
        drop(place);
        if std::fs::rename(&path, &to).is_err() {
            let _ = std::fs::remove_file(&to);
            return no(503);
        }
        {
            let mut inner = lock(&self.inner);
            inner.there.insert(path, to.clone());
            inner.fresh.insert(to.clone());
        }
        self.moved(None, 0);
        (self.tell)(News::Arrived(to));
        (200, json!({}))
    }
}

/// The four digits that both sides show.
fn digits(key: &[u8]) -> String {
    let [a, b, c, d, ..] = sign(key, b"digits");
    format!("{:04}", u32::from_be_bytes([a, b, c, d]) % 10_000)
}

/// Opens what came of a file before, to write on at its end.
fn resume(path: &Path, size: u64) -> std::io::Result<(File, u64)> {
    let mut file = OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    if file.metadata()?.len() > size {
        file.set_len(0)?;
    }
    let have = file.seek(SeekFrom::End(0))?;
    Ok((file, have))
}

/// The page, in the language of the island.
fn page() -> String {
    let words = json!({
        "title": tr("Send to your computer"),
        "wait": tr("Click Allow on your computer"),
        "same": tr("It shows the same number"),
        "send": tr("Send files"),
        "open": tr("Keep this page open and the screen on until it is done"),
        "done": tr("On your shelf"),
        "waiting": tr("Waiting"),
        "seconds": tr("{} s left"),
        "minutes": tr("{} min left"),
        "speed": tr("Connection speed"),
        "again": tr("Trying again"),
        "pick": tr("Choose this file once more to go on"),
        "full": tr("There is no room for it on your computer"),
        "folder": tr("The folder for it cannot be opened. Choose another one in the settings of Skylight"),
        "over": tr("The connection ended. Scan the code on your computer again"),
        "lost": tr("Your computer does not answer. Is the phone on the same Wi-Fi?"),
        "called": tr("Name of this phone"),
        "ask": tr("What is this phone called?"),
        "why": tr("Your computer shows this name, so you know who sends. The phone remembers it"),
        "example": tr("Such as Anna\u{2019}s phone"),
        "go": tr("Continue"),
        "all": tr("All {} files are on your computer"),
        "one": tr("The file is on your computer"),
        "some": tr("Some files did not arrive. See below"),
    });
    // Nothing in it may end the script it stands in.
    PAGE.replace("{/*words*/}", &words.to_string().replace('<', "\\u003c"))
}

static NOW: Mutex<Option<Arc<Session>>> = Mutex::new(None);
/// Goes up with each start and stop, so that a start that takes long can tell
/// that it is not wanted any more.
static TURN: AtomicU64 = AtomicU64::new(0);

fn tell(news: News) {
    post(Event::Phone(news));
}

/// Where files go: the folder that was chosen, or one in the downloads.
pub fn folder(chosen: &str) -> PathBuf {
    let chosen = Path::new(chosen);
    if chosen.is_absolute() { chosen.into() } else { crate::custom::downloads().join("Skylight") }
}

/// Another folder was chosen. What is on its way still goes to the one before.
pub fn set_folder(to: PathBuf) {
    if let Some(session) = &*lock(&NOW) {
        *lock(&session.folder) = to;
    }
}

/// Shows a new code. What was there before ends.
pub fn start(folder: PathBuf) {
    begin(false, folder);
}

/// Has the system let phones in, which it asks the user about, and starts.
pub fn permit(folder: PathBuf) {
    begin(true, folder);
}

fn begin(ask: bool, folder: PathBuf) {
    stop();
    let turn = TURN.load(Ordering::SeqCst);
    let wanted = move || TURN.load(Ordering::SeqCst) == turn;
    super::work("phone", move || {
        let say = |stage| if wanted() { tell(News::Stage(stage)) };
        say(if ask { Stage::Asking } else { Stage::Starting });
        // It may be on a drive that is not there today.
        if std::fs::create_dir_all(&folder).is_err() {
            return say(Stage::Trouble(tr("The folder for files cannot be opened. Choose another one in the settings")));
        }
        if ask {
            os::allow();
        }
        // Not before: Windows would block it for good as soon as it listens.
        if !os::allowed() {
            return say(Stage::Closed(ask));
        }
        let Some(ip) = os::addresses().first().copied() else {
            return say(Stage::Trouble(tr("This computer is not on a network")));
        };
        // Only there, so that no other network it is on can reach it.
        let Some(listener) = listen(ip) else {
            return say(Stage::Trouble(tr("The connection could not be opened")));
        };
        let mut key = [0; 16];
        chance(&mut key);
        let port = listener.local_addr().map_or(0, |a| a.port());
        // Without random numbers it would not be safe.
        if key == [0; 16] || port == 0 {
            return say(Stage::Trouble(tr("The connection could not be opened")));
        }
        let session = Session::new(key, folder, Box::new(tell));
        {
            let mut now = lock(&NOW);
            if !wanted() {
                return;
            }
            *now = Some(session.clone());
        }
        session.stage(Stage::Code(format!("http://{ip}:{port}/#{}", hex(&key))));
        session.run(&listener);
    });
}

fn listen(ip: Ipv4Addr) -> Option<TcpListener> {
    let on = |port| TcpListener::bind(SocketAddr::new(IpAddr::V4(ip), port)).ok();
    // The same one if it can be, for whoever has to open it in a firewall.
    (PORT..PORT + PORTS).chain([0]).find_map(on)
}

pub fn stop() {
    let mut now = lock(&NOW);
    TURN.fetch_add(1, Ordering::SeqCst);
    if let Some(session) = now.take() {
        session.on.store(false, Ordering::Relaxed);
    }
}

/// The user let the phone in that asks.
pub fn let_in() {
    let now = lock(&NOW).clone();
    if let Some(session) = now {
        session.let_in();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    const KEY: [u8; 16] = [7; 16];
    const DEVICE: &str = "00112233445566778899aabbccddeeff";

    /// A session that answers on this computer only.
    struct Here {
        at: SocketAddr,
        session: Arc<Session>,
        news: Receiver<News>,
        folder: PathBuf,
        n: std::cell::Cell<u64>,
    }

    impl Here {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("skylight-phone-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            let (send, news) = channel();
            let send = Mutex::new(send);
            let session = Session::new(KEY, folder.clone(), Box::new(move |n| _ = lock(&send).send(n)));
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let (at, on) = (listener.local_addr().unwrap(), session.clone());
            std::thread::spawn(move || on.run(&listener));
            Self { at, session, news, folder, n: 1.into() }
        }

        fn raw(&self, bytes: &[u8]) -> (u16, Value) {
            let mut stream = TcpStream::connect(self.at).unwrap();
            let _ = stream.write_all(bytes);
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let mut all = vec![];
            let _ = stream.read_to_end(&mut all);
            let text = String::from_utf8_lossy(&all);
            let status = text.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
            (status, text.split_once("\r\n\r\n").and_then(|(_, b)| serde_json::from_str(b).ok()).unwrap_or_default())
        }

        /// As the page does it. `sent` of the body really go out.
        fn ask_with(&self, key: &[u8], n: u64, method: &str, target: &str, body: &[u8], sent: usize) -> (u16, Value) {
            let hash = if target.starts_with("/part") || target == "/speed" { "-".into() } else { hex(&sha256(body)) };
            let whole = if target.contains('?') { target.into() } else { format!("{target}?") };
            let sum = hex(&sign(key, format!("{method} {whole}\n{n}\n{}\n{hash}", body.len()).as_bytes()));
            let head = format!("{method} {target} HTTP/1.1\r\nUser-Agent: iPhone\r\nX-Skylight: {n}.{sum}\r\nContent-Length: {}\r\n\r\n", body.len());
            self.raw(&[head.as_bytes(), &body[..sent]].concat())
        }

        fn ask(&self, method: &str, target: &str, body: &[u8]) -> (u16, Value) {
            self.n.set(self.n.get() + 1);
            self.ask_with(&guest(), self.n.get(), method, target, body, body.len())
        }

        fn hello(&self, device: &str) -> u16 {
            self.ask_with(&KEY, 1, "POST", "/hello", json!({ "device": device }).to_string().as_bytes(), 45).0
        }

        fn enter(self) -> Self {
            assert_eq!(self.hello(DEVICE), 200);
            self.session.let_in();
            self
        }

        fn start(&self, name: &str, size: usize) -> (u16, Value) {
            self.ask("POST", "/start", json!({ "name": name, "size": size, "date": 5 }).to_string().as_bytes())
        }

        fn arrived(&self) -> Vec<PathBuf> {
            self.news.try_iter().filter_map(|n| if let News::Arrived(path) = n { Some(path) } else { None }).collect()
        }
    }

    impl Drop for Here {
        fn drop(&mut self) {
            self.session.on.store(false, Ordering::Relaxed);
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    /// Whether it comes to that, on a slow computer too.
    fn soon(mut there: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if there() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    fn guest() -> [u8; 32] {
        sign(&KEY, format!("phone {DEVICE}").as_bytes())
    }

    fn bytes(long: usize) -> Vec<u8> {
        (0..long).map(|i| (i * 31 % 251) as u8).collect()
    }

    #[test]
    fn it_signs_like_everybody_else() {
        // From RFC 4231.
        assert_eq!(hex(&sign(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        let long = sign(&[0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First");
        assert_eq!(hex(&long), "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54");
        // What the script of the page makes of the same.
        assert_eq!(digits(&guest()), "8032");
    }

    #[test]
    fn nobody_gets_in_without_the_code_and_a_click() {
        let here = Here::new("door");
        // Nobody is there yet.
        assert_eq!(here.ask("GET", "/state", b"").0, 403);
        let wrong = here.ask_with(&[8; 16], 1, "POST", "/hello", json!({ "device": DEVICE }).to_string().as_bytes(), 45);
        assert_eq!(wrong.0, 403);
        assert_eq!(here.hello("zz112233445566778899aabbccddeeff"), 403);
        assert_eq!(here.hello(DEVICE), 200);
        let Ok(News::Stage(Stage::Knock(name, shown))) = here.news.recv() else { panic!() };
        assert_eq!((name.as_str(), shown), ("iPhone", digits(&guest())));
        // Its owner has a better name for it, without anything hidden in it.
        assert_eq!(here.ask("POST", "/name", json!({ "name": " Anna's\u{202e} phone" }).to_string().as_bytes()), (200, json!({ "name": "Anna's phone" })));
        let Ok(News::Stage(again)) = here.news.recv() else { panic!() };
        assert_eq!(again, Stage::Knock("Anna's phone".into(), digits(&guest())));
        assert_eq!(here.ask("POST", "/name", json!({ "name": " " }).to_string().as_bytes()).0, 400);
        // Someone else with a picture of the code.
        assert_eq!(here.hello("ff112233445566778899aabbccddeeff"), 403);
        // It waits, and cannot do a thing.
        assert_eq!(here.ask("GET", "/state", b""), (200, json!({ "in": false, "speed": null })));
        assert_eq!(here.start("a.txt", 3).0, 403);
        assert!(!here.folder.exists());
        here.session.let_in();
        assert_eq!(here.ask("GET", "/state", b""), (200, json!({ "in": true, "speed": null })));
        assert_eq!(here.start("a.txt", 3).0, 200);
        // Loaded anew, it is the same phone.
        assert_eq!(here.hello(DEVICE), 200);
        here.session.on.store(false, Ordering::Relaxed);
    }

    #[test]
    fn it_says_how_much_is_there_while_more_comes() {
        let here = Here::new("have");
        assert_eq!(here.hello(DEVICE), 200);
        assert_eq!(here.ask("GET", "/have?id=1", b"").0, 403);
        here.session.let_in();
        let id = here.start("a.bin", 10).1["id"].clone();
        assert_eq!(here.ask("GET", &format!("/have?id={id}"), b""), (200, json!({ "have": 0 })));
        // Asking does not get in the way of what is being written.
        let part = here.ask("PUT", &format!("/part?id={id}&at=0"), b"abcd");
        assert_eq!(part, (200, json!({ "have": 4 })));
        assert_eq!(here.ask("GET", &format!("/have?id={id}"), b""), (200, json!({ "have": 4 })));
        assert_eq!(here.ask("PUT", &format!("/part?id={id}&at=4"), b"efghij").0, 200);
        assert_eq!(here.ask("GET", "/have?id=99", b"").0, 404);
    }

    #[test]
    fn the_connection_is_tried_and_nothing_of_that_is_kept() {
        let here = Here::new("trial");
        here.hello(DEVICE);
        assert_eq!(here.ask("PUT", "/speed", &bytes(1000)).0, 403);
        here.session.let_in();
        assert_eq!(here.ask("PUT", "/speed", &bytes(TRIAL as usize)).0, 200);
        let last = here.news.try_iter().last();
        assert!(matches!(last, Some(News::Stage(Stage::In(_, None, Some(1..))))));
        assert_eq!(here.ask("PUT", "/speed", &bytes(TRIAL as usize + 1)).0, 400);
        assert!(here.ask("GET", "/state", b"").1["speed"].as_u64().is_some());
        assert!(std::fs::read_dir(&here.folder).map_or(0, |d| d.count()) == 0);
    }

    #[test]
    fn the_speed_is_what_really_came() {
        let start = Instant::now();
        let mut pace = Pace::default();
        assert_eq!(pace.tell(start), 0);
        // 10 MB a second, told four times a second.
        for i in 1..=12 {
            pace.add(2_500_000);
            let speed = pace.tell(start + Duration::from_millis(250 * i));
            assert!((9_900_000..=10_100_000).contains(&speed), "{speed}");
        }
        // Half as fast is seen after a moment, and a rest does not count.
        let speeds: Vec<u64> = (13..=24).map(|i| { pace.add(1_250_000); pace.tell(start + Duration::from_millis(250 * i)) }).collect();
        assert!(speeds.windows(2).all(|s| s[1] < s[0]) && (5_000_000..5_200_000).contains(speeds.last().unwrap()), "{speeds:?}");
        pace.add(9_000_000);
        assert_eq!(pace.tell(start + Duration::from_secs(60)), 0);
    }

    #[test]
    fn nothing_hides_in_a_name() {
        assert_eq!(clean("  Anna\u{2019}s \n phone\u{202e}\u{200b}\u{7} ").as_deref(), Some("Anna\u{2019}s phone"));
        assert_eq!(clean("\u{200b} \t"), None);
        assert_eq!(clean(&"x".repeat(500)).unwrap().len(), LETTERS);
    }

    #[test]
    fn it_tells_once_when_all_files_are_there() {
        let here = Here::new("all").enter();
        let told = || here.news.try_iter().filter_map(|n| if let News::All(name, many) = n { Some((name, many)) } else { None }).collect::<Vec<_>>();
        let id = |name: &str| here.start(name, 0).1["id"].as_u64().unwrap();
        let (a, b) = (id("a.txt"), id("b.txt"));
        assert_eq!(here.ask("POST", &format!("/done?id={a}"), b"").0, 200);
        // One is still on its way.
        assert_eq!((here.ask("POST", "/all", b"").0, told()), (200, vec![]));
        assert_eq!(here.ask("POST", &format!("/done?id={b}"), b"").0, 200);
        assert_eq!((here.ask("POST", "/all", b"").0, told()), (200, vec![("iPhone".into(), 2)]));
        assert_eq!((here.ask("POST", "/all", b"").0, told()), (200, vec![]));
    }

    #[test]
    fn a_request_counts_once_and_only_as_it_was_signed() {
        let here = Here::new("sign").enter();
        let body = json!({ "name": "a", "size": 1 }).to_string();
        assert_eq!(here.ask_with(&guest(), 900, "POST", "/start", body.as_bytes(), body.len()).0, 200);
        assert_eq!(here.ask_with(&guest(), 900, "POST", "/start", body.as_bytes(), body.len()).0, 403);
        assert_eq!(here.ask_with(&KEY, 901, "GET", "/state", b"", 0).0, 403);
        let sum = hex(&sign(&guest(), b"GET /state?\n902\n0\n-"));
        for sign in ["", ".", "902.", &format!("902.{sum}"), &format!("-1.{sum}"), &format!("99999999999999999999999.{sum}")] {
            assert_eq!(here.raw(format!("GET /state HTTP/1.1\r\nX-Skylight: {sign}\r\n\r\n").as_bytes()).0, 403, "{sign}");
        }
        let mut once = Once::default();
        assert!(once.fresh(100_000) && once.fresh(99_000) && !once.fresh(99_000) && !once.fresh(1));
        assert!(once.fresh(u64::MAX) && !once.fresh(u64::MAX));
    }

    #[test]
    fn a_file_comes_in_pieces_and_goes_on_where_it_stopped() {
        let here = Here::new("file").enter();
        let all = bytes(300_000);
        let id = here.start("holiday.mp4", all.len()).1["id"].as_u64().unwrap();
        let part = |at: usize| format!("/part?id={id}&at={at}");
        assert_eq!(here.ask("PUT", &part(0), &all[..100_000]), (200, json!({ "have": 100_000 })));
        // It broke off after a part of this one.
        here.n.set(here.n.get() + 1);
        here.ask_with(&guest(), here.n.get(), "PUT", &part(100_000), &all[100_000..200_000], 70_000);
        assert_eq!(here.start("holiday.mp4", all.len()).1, json!({ "id": id, "have": 170_000 }));
        // Neither again, nor with a hole, nor too much, nor before all is there.
        for at in [0, 100_000, 180_000] {
            assert_eq!(here.ask("PUT", &part(at), b"x"), (409, json!({ "have": 170_000 })));
        }
        assert_eq!(here.ask("PUT", &part(170_000), &all[..200_000]).0, 409);
        assert_eq!(here.ask("PUT", &format!("/part?id={id}&at={}", u64::MAX), b"x").0, 409);
        assert_eq!(here.ask("POST", &format!("/done?id={id}"), b"").0, 409);
        assert!(here.arrived().is_empty());
        assert_eq!(here.ask("PUT", &part(170_000), &all[170_000..]).0, 200);
        assert_eq!(here.ask("POST", &format!("/done?id={id}"), b"").0, 200);
        let there = here.arrived();
        assert_eq!(there, [here.folder.join("holiday.mp4")]);
        assert!(std::fs::read(&there[0]).unwrap() == all);
        assert_eq!(std::fs::read_dir(&here.folder).unwrap().count(), 1);
        assert_eq!(here.ask("POST", &format!("/done?id={id}"), b"").0, 404);
        // Had the phone not heard of it, it would not send it all again.
        assert_eq!(here.start("holiday.mp4", all.len()).1["there"], true);
        std::fs::remove_file(&there[0]).unwrap();
        assert_eq!(here.start("holiday.mp4", all.len()).1["have"], 0);
    }

    #[test]
    fn another_day_it_still_goes_on() {
        let all = bytes(5000);
        let here = Here::new("later").enter();
        let id = here.start("a.bin", all.len()).1["id"].as_u64().unwrap();
        here.ask("PUT", &format!("/part?id={id}&at=0"), &all[..2000]);
        lock(&here.session.inner).files.clear();
        let said = here.start("a.bin", all.len()).1;
        assert_eq!(said["have"], 2000);
        // One with that name, but another size, is another file.
        assert_eq!(here.start("a.bin", 4000).1["have"], 0);
        here.ask("PUT", &format!("/part?id={}&at=2000", said["id"]), &all[2000..]);
        here.ask("POST", &format!("/done?id={}", said["id"]), b"");
        assert!(std::fs::read(here.folder.join("a.bin")).unwrap() == all);
    }

    #[test]
    fn no_name_leads_elsewhere_or_over_another_file() {
        let here = Here::new("name").enter();
        let send = |name: &str| {
            // Another one each time.
            here.n.set(here.n.get() + 1);
            let about = json!({ "name": name, "size": 0, "date": here.n.get() }).to_string();
            let id = here.ask("POST", "/start", about.as_bytes()).1["id"].as_u64().unwrap();
            assert_eq!(here.ask("POST", &format!("/done?id={id}"), b"").0, 200, "{name}");
            let there = here.arrived();
            assert_eq!(there[0].parent(), Some(here.folder.as_path()), "{name}");
            there[0].file_name().unwrap().to_string_lossy().into_owned()
        };
        assert_eq!([send("a.txt"), send("a.txt")], ["a.txt", "2 a.txt"]);
        for name in ["../../evil.exe", "..\\..\\evil.exe", "C:\\evil.exe", "/etc/evil.exe"] {
            assert!(send(name).ends_with("evil.exe"));
        }
        assert_ne!(send("CON"), "CON");
        assert_ne!(send("nul.txt"), "nul.txt");
        let long = send(&format!("{}.jpeg", "\u{1f338}".repeat(400)));
        assert!(long.len() <= NAME && long.ends_with(".jpeg"));
        // An end that is far too long is cut as well.
        assert!(send(&format!("a.{}", "\u{1f338}".repeat(400))).len() <= NAME);
    }

    #[test]
    fn a_full_disk_and_nonsense_are_told() {
        let here = Here::new("odd").enter();
        if os::free(&std::env::temp_dir()).is_some() {
            assert_eq!(here.start("huge", 1 << 60).0, 507);
            assert_eq!(std::fs::read_dir(&here.folder).unwrap().count(), 0);
        }
        for body in ["", "[]", "{}", "{\"name\":3}", "{\"name\":\"a\",\"size\":-1}", "{\"name\":\"a\",\"size\":1.5}"] {
            assert_eq!(here.ask("POST", "/start", body.as_bytes()).0, 400, "{body}");
        }
        for target in ["/part", "/part?id=x&at=0", "/part?id=99&at=0", "/done?id=99", "/nothing"] {
            let method = if target.starts_with("/part") { "PUT" } else { "POST" };
            assert_eq!(here.ask(method, target, b"").0, 404, "{target}");
        }
        assert_eq!(here.ask("POST", "/start", &vec![b' '; http::SMALL as usize + 1]).0, 400);
        // Not HTTP at all.
        assert_eq!(here.raw(&bytes(9000)).0, 0);
        assert_eq!(here.ask("GET", "/state", b"").0, 200);
    }

    #[test]
    fn another_folder_counts_for_the_next_file() {
        let here = Here::new("folder").enter();
        let send = |id: &Value| {
            here.ask("PUT", &format!("/part?id={id}&at=0"), b"abc");
            here.ask("POST", &format!("/done?id={id}"), b"")
        };
        let first = here.start("a.txt", 3).1["id"].clone();
        let other = here.folder.join("other");
        *lock(&here.session.folder) = other.clone();
        let then = here.start("b.txt", 3).1["id"].clone();
        assert_eq!((send(&first).0, send(&then).0), (200, 200));
        assert_eq!(here.arrived(), [here.folder.join("a.txt"), other.join("b.txt")]);
        // One that cannot be made, as there is a file in its place.
        *lock(&here.session.folder) = other.join("b.txt").join("x");
        assert_eq!(here.start("c.txt", 3).0, 503);
        let own = if cfg!(windows) { "D:\\Phone" } else { "/phone" };
        assert_eq!(folder(own), Path::new(own));
        for none in ["", "Phone", "../x"] {
            assert!(folder(none).ends_with("Downloads/Skylight"));
        }
    }

    #[test]
    fn once_it_is_over_nothing_more_comes() {
        let here = Here::new("over").enter();
        let id = here.start("a", 9).1["id"].as_u64().unwrap();
        here.session.on.store(false, Ordering::Relaxed);
        std::thread::sleep(LOOK * 3);
        // It hears that, and then nobody is there any more.
        assert_eq!(here.ask("GET", "/state", b"").0, 403);
        assert_eq!(here.ask("PUT", &format!("/part?id={id}&at=0"), b"abc").0, 403);
        assert_eq!(here.hello(DEVICE), 403);
        assert!(soon(|| TcpStream::connect_timeout(&here.at, Duration::from_millis(300)).is_err()));
        assert_eq!(std::fs::metadata(here.folder.read_dir().unwrap().next().unwrap().unwrap().path()).unwrap().len(), 0);
    }

    #[test]
    fn a_file_that_was_given_up_keeps_nothing_quiet() {
        let here = Here::new("left").enter();
        here.start("left.txt", 1000);
        std::thread::sleep(STILL + LOOK);
        let id = here.start("a.txt", 0).1["id"].clone();
        assert_eq!(here.ask("POST", &format!("/done?id={id}"), b"").0, 200);
        assert_eq!(here.ask("POST", "/all", b"").0, 200);
        assert_eq!(here.news.try_iter().filter(|n| matches!(n, News::All(_, 1))).count(), 1);
    }

    #[test]
    fn a_file_that_is_sent_again_is_there_again() {
        let here = Here::new("again").enter();
        let id = here.start("a.txt", 0).1["id"].clone();
        assert_eq!(here.ask("POST", &format!("/done?id={id}"), b"").0, 200);
        let to = here.folder.join("a.txt");
        assert_eq!(here.arrived(), std::slice::from_ref(&to));
        assert_eq!(here.start("a.txt", 0).1["there"], true);
        assert_eq!(here.arrived(), std::slice::from_ref(&to));
        // It is one file, however often it came.
        here.ask("POST", "/all", b"");
        assert_eq!(here.news.try_iter().filter(|n| matches!(n, News::All(_, 1))).count(), 1);
    }

    #[test]
    fn nobody_keeps_the_phone_out_by_being_slow() {
        let here = Here::new("slow");
        let slow = || {
            let mut stream = TcpStream::connect(here.at).unwrap();
            stream.write_all(b"POST /start HTTP/1.1\r\nContent-Length: 1000\r\n\r\n").unwrap();
            stream
        };
        let mut all: Vec<_> = (0..GUESTS).map(|_| slow()).collect();
        // Never more than some from one address.
        let mut most = 0;
        assert!(soon(|| {
            most = most.max(lock(&here.session.busy).len());
            most == EACH
        }));
        // A little now and then does not give them more time.
        assert!(soon(|| {
            all.iter_mut().for_each(|s| _ = s.write_all(b"x"));
            most = most.max(lock(&here.session.busy).len());
            lock(&here.session.busy).is_empty()
        }));
        assert_eq!(most, EACH);
        assert_eq!(here.hello(DEVICE), 200);
    }

    /// To try the page in a browser, and large files. It lets anybody in who has
    /// the code, but only from this computer.
    #[test]
    #[ignore]
    fn it_can_be_tried_by_hand() {
        let folder = PathBuf::from(std::env::var_os("SKYLIGHT_TRY").expect("a folder"));
        let (send, news) = channel();
        let send = Mutex::new(send);
        let session = Session::new(KEY, folder, Box::new(move |n| _ = lock(&send).send(n)));
        let listener = TcpListener::bind("127.0.0.1:47899").unwrap();
        println!("http://127.0.0.1:47899/#{} of {}", hex(&KEY), std::process::id());
        let on = session.clone();
        std::thread::spawn(move || on.run(&listener));
        for news in news {
            match news {
                News::Stage(Stage::Knock(..)) => {
                    std::thread::sleep(Duration::from_secs(4));
                    session.let_in();
                }
                News::Stage(Stage::Over) => return,
                News::Arrived(path) => println!("{}", path.display()),
                News::All(name, many) => println!("{name} sent {many}"),
                News::Stage(_) => {}
            }
        }
    }

    #[test]
    fn the_page_has_its_words() {
        let page = page();
        assert!(page.contains("\"send\":") && !page.contains("/*words*/"));
        // Nothing from elsewhere.
        assert!(!page.contains("http://") && !page.contains("https://") && !page.contains("src="));
    }
}
