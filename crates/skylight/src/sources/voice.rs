//! Who is in the user's voice channel and who is talking, told by the voice
//! chat app itself over its local pipe. No sound is read here. Needs the
//! user's permission once, asked by the chat app.

use crate::i18n::tr;
use super::apps::app;
use super::media::Art;
use super::{post, web, Event};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::core::Result;

#[cfg_attr(windows, path = "../windows/sources/voice.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/voice.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/voice.rs")]
mod sys;
#[cfg(windows)]
pub(super) fn sealed(data: &[u8], lock: bool) -> windows::core::Result<Vec<u8>> {
    sys::sealed(data, lock)
}
use sys::{keep, kept, picture, random, thread_setup, Pipe, Wake};
pub(super) use sys::sha256;
/// Fills it with random bytes that nobody can guess.
pub(super) fn chance(bytes: &mut [u8]) {
    random(bytes);
}

/// This app as registered with the chat service. Not a secret. The service only
/// lets in its testers, so others can use an app of their own.
pub const APP: &str = "1584995111119355997";
/// Where an app of one's own is made.
pub const DEVELOPERS: &str = "https://discord.com/developers/applications";
/// Where the service would send a browser; here it only has to match.
pub const BACK: &str = "http://127.0.0.1";
const SCOPES: [&str; 3] = ["rpc", "rpc.voice.read", "rpc.voice.write"];
const HOST: &str = "discord.com";
const PICTURES: &str = "cdn.discordapp.com";
/// Events that belong to one channel.
const LIVE: [&str; 5] =
    ["SPEAKING_START", "SPEAKING_STOP", "VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE"];
/// Wait before looking for the chat app again.
const AGAIN: Duration = Duration::from_secs(10);
/// What it closes a connection with when it does not know the app.
const NO_SUCH_APP: i64 = 4000;

/// Why it is not connected.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The desktop app is not there, or went away.
    NotOpen,
    /// The built-in app only lets in its testers.
    NotLetIn,
    /// The user said no.
    Cancelled,
    Offline,
    /// There is no app with the user's ID.
    WrongId,
    /// The user's app lacks the address, or is not a public client.
    Redirect,
    NotPublic,
    /// The permission ran out or was taken back.
    Expired,
    /// Anything else, in the words of the chat app.
    Other(String),
}

#[derive(Clone, Default)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub picture: Option<Arc<Art>>,
    pub muted: bool,
    pub deaf: bool,
    pub talking: bool,
}

#[derive(Clone, Default)]
pub struct Room {
    id: String,
    server_id: String,
    pub name: String,
    pub server: String,
    /// Picture of the server. Private calls have none.
    pub icon: Option<Arc<Art>>,
    pub people: Vec<Person>,
    /// Id of the user.
    pub me: String,
    pub muted: bool,
    pub deaf: bool,
    /// The chat app did not accept the last change.
    pub refused: bool,
    /// Unix seconds.
    pub since: i64,
    /// The chat app.
    pub path: String,
    pub pids: Vec<u32>,
}

impl Room {
    fn person(&mut self, id: &str) -> Option<&mut Person> {
        self.people.iter_mut().find(|p| p.id == id)
    }

    /// Adds or updates someone. Gives the path of a picture to fetch.
    fn state(&mut self, d: &Value) -> Option<(String, String)> {
        let user = &d["user"];
        let id = user["id"].as_str()?.to_string();
        let flag = |k: &str| d["voice_state"][k].as_bool().unwrap_or(false);
        let name = [&d["nick"], &user["global_name"], &user["username"]]
            .into_iter().filter_map(Value::as_str).find(|n| !n.is_empty()).unwrap_or(tr("Someone")).to_string();
        let (muted, deaf) = (flag("mute") || flag("self_mute"), flag("deaf") || flag("self_deaf"));
        let new = self.person(&id).is_none();
        if new {
            self.people.push(Person { id: id.clone(), ..Default::default() });
        }
        let p = self.person(&id)?;
        (p.name, p.muted, p.deaf) = (name, muted, deaf);
        // Someone who mutes in the middle of a word is no longer heard.
        p.talking &= !muted;
        let hash = user["avatar"].as_str().filter(|_| new)?;
        plain(&id).then(|| plain(hash)).filter(|ok| *ok)?;
        Some((id.clone(), format!("/avatars/{id}/{hash}.png?size=64")))
    }

    /// Follows one live event. False when nothing changed.
    fn live(&mut self, event: &str, d: &Value) -> bool {
        match event {
            "SPEAKING_START" | "SPEAKING_STOP" => {
                let on = event == "SPEAKING_START";
                match d["user_id"].as_str().and_then(|id| self.person(id)) {
                    Some(p) if p.talking != on => p.talking = on,
                    _ => return false,
                }
            }
            "VOICE_STATE_DELETE" => {
                let id = d["user"]["id"].as_str().unwrap_or_default();
                self.people.retain(|p| p.id != id);
            }
            _ => return false,
        }
        true
    }
}

/// Safe to put into an address.
fn plain(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Name of the chat app, from the address of its service.
pub fn name() -> String {
    super::ai::name(HOST.split('.').next().unwrap_or_default())
}

/// True for the chat app itself, in any of its versions.
pub fn is(path: &str) -> bool {
    super::apps::stem(path).starts_with(HOST.split('.').next().unwrap_or_default())
}

/// What mute and deafen become when one of them is pressed. Speaking needs
/// hearing, so un-muting ends both, the way the chat app does it.
fn press((muted, deaf): (bool, bool), deafen: bool) -> (bool, bool) {
    match (deafen, deaf) {
        (true, _) => (muted, !deaf),
        (false, true) => (false, false),
        (false, false) => (!muted, false),
    }
}

enum Do {
    Link,
    Unlink,
    /// Sign in with this app from now on, or with the built-in one if empty.
    Use(String),
    /// The user pressed mute, or deafen.
    Press(bool),
    /// A picture arrived for a person, or for the server.
    Picture(String, Arc<Art>),
}

/// Sends wishes to the worker.
#[derive(Clone)]
pub struct Remote {
    send: Sender<Do>,
    wake: Wake,
}

impl Remote {
    fn tell(&self, what: Do) {
        let _ = self.send.send(what);
        self.wake.set();
    }
    /// Asks the chat app for permission.
    pub fn link(&self) { self.tell(Do::Link) }
    pub fn unlink(&self) { self.tell(Do::Unlink) }
    pub fn use_app(&self, id: &str) { self.tell(Do::Use(id.into())) }
    pub fn mute(&self) { self.tell(Do::Press(false)) }
    pub fn deafen(&self) { self.tell(Do::Press(true)) }
}

/// `side` is the size of pictures in pixels, and `own` the ID of the user's own
/// app, if there is one.
pub fn start(side: u32, own: &str) -> Result<Remote> {
    let wake = Wake::new()?;
    let (send, wishes) = channel();
    let remote = Remote { send, wake };
    let back = remote.clone();
    let own = own.to_string();
    std::thread::spawn(move || {
        thread_setup();
        Worker { wishes, remote: back, side, own, app: APP.into(), pipe: None, asking: false, renewed: false, me: String::new(), room: None, set: (false, false), sent: 0, refused: false }.run()
    });
    Ok(remote)
}

struct Worker {
    wishes: Receiver<Do>,
    remote: Remote,
    side: u32,
    /// The ID of the user's own app, or empty.
    own: String,
    /// The app this connection is made with.
    app: String,
    pipe: Option<Pipe>,
    /// The user wants to connect and has not been asked yet.
    asking: bool,
    /// The sign-in was already renewed on this connection.
    renewed: bool,
    me: String,
    room: Option<Room>,
    /// The user's own mute and deafen switches.
    set: (bool, bool),
    /// Changes the chat app has not answered yet.
    sent: u32,
    refused: bool,
}

impl Worker {
    fn run(mut self) {
        loop {
            let wanted = self.asking || linked();
            if self.pipe.is_none() && wanted {
                self.pipe = Pipe::open().ok();
                self.renewed = false;
                if self.pipe.is_some() {
                    // A kept sign-in only works with the app that made it.
                    self.app = match Key::load().filter(|_| !self.asking) {
                        Some(key) => key.app,
                        None if self.own.is_empty() => APP.into(),
                        None => self.own.clone(),
                    };
                }
                match &mut self.pipe {
                    Some(p) => { let _ = p.send(0, &json!({ "v": 1, "client_id": self.app })); }
                    None if self.asking => self.failed(Trouble::NotOpen),
                    None => {}
                }
            }
            let wake = self.remote.wake.clone();
            match &mut self.pipe {
                Some(pipe) => match pipe.wait(&wake) {
                    Ok(messages) => {
                        for (op, m) in messages {
                            self.message(op, m);
                        }
                    }
                    Err(_) => {
                        self.close();
                        if self.asking {
                            self.failed(Trouble::NotOpen);
                        }
                        wake.wait(Some(AGAIN));
                    }
                },
                None => {
                    wake.wait(linked().then_some(AGAIN));
                }
            }
            while let Ok(wish) = self.wishes.try_recv() {
                self.wish(wish);
            }
        }
    }

    fn close(&mut self) {
        self.pipe = None;
        self.sent = 0;
        self.leave();
    }

    fn leave(&mut self) {
        if self.room.take().is_some() {
            post(Event::Voice(None));
        }
    }

    fn failed(&mut self, why: Trouble) {
        self.asking = false;
        post(Event::Linked(Some(why)));
    }

    fn wish(&mut self, wish: Do) {
        match wish {
            Do::Link => {
                self.asking = true;
                // A new connection starts with the question.
                self.close();
            }
            Do::Unlink => {
                self.asking = false;
                self.close();
                forget();
                post(Event::Linked(None));
            }
            Do::Use(own) => self.own = own,
            Do::Press(deafen) => {
                if self.pipe.is_none() {
                    return;
                }
                let (old, new) = (self.set, press(self.set, deafen));
                let mut change = json!({});
                if new.0 != old.0 { change["mute"] = new.0.into(); }
                if new.1 != old.1 { change["deaf"] = new.1.into(); }
                // Shown at once; the answer corrects it if need be.
                self.sent += 1;
                self.refused = false;
                self.set = new;
                self.show();
                self.ask("SET_VOICE_SETTINGS", change, None);
            }
            Do::Picture(id, art) => {
                let Some(room) = &mut self.room else { return };
                if id == room.server_id {
                    room.icon = Some(art);
                } else if let Some(p) = room.person(&id) {
                    p.picture = Some(art);
                }
                self.tell();
            }
        }
    }

    fn tell(&self) {
        if let Some(room) = &self.room {
            post(Event::Voice(Some(Box::new(room.clone()))));
        }
    }

    fn ask(&mut self, what: &str, args: Value, event: Option<&str>) {
        let mut m = json!({ "cmd": what, "args": args, "nonce": what });
        if let Some(e) = event {
            m["evt"] = e.into();
        }
        if let Some(pipe) = &mut self.pipe {
            let _ = pipe.send(1, &m);
        }
    }

    fn fetch(&self, id: String, path: String) {
        let (remote, side) = (self.remote.clone(), self.side);
        std::thread::spawn(move || {
            thread_setup();
            if let Ok(art) = web::get(PICTURES, &path).and_then(|b| picture(&b, side)) {
                remote.tell(Do::Picture(id, Arc::new(art)));
            }
        });
    }

    fn sign_in(&mut self, key: &Key) {
        self.ask("AUTHENTICATE", json!({ "access_token": key.access }), None);
    }

    fn message(&mut self, op: u32, m: Value) {
        if op == 2 {
            // Refused, such as when this app is not allowed for the account.
            self.close();
            self.failed(refusal(&self.app, m["code"].as_i64().unwrap_or(0), m["message"].as_str().unwrap_or_default()));
            self.remote.wake.wait(Some(AGAIN));
            return;
        }
        if op == 3 {
            if let Some(pipe) = &mut self.pipe {
                let _ = pipe.send(4, &m);
            }
            return;
        }
        let d = &m["data"];
        let event = m["evt"].as_str().unwrap_or_default();
        let bad = event == "ERROR";
        match m["cmd"].as_str().unwrap_or_default() {
            "DISPATCH" if event == "READY" => {
                if self.asking {
                    let proof = secret();
                    let args = json!({
                        "client_id": self.app, "scopes": SCOPES,
                        "code_challenge": challenge(&proof), "code_challenge_method": "S256",
                    });
                    self.renewed = false;
                    self.ask("AUTHORIZE", args, None);
                    PROOF.set(proof);
                } else if let Some(key) = Key::load() {
                    // Renewed a day early, so it never runs out in a call.
                    let key = if key.ends < super::ai::now() + 86_400 { key.renew().unwrap_or(key) } else { key };
                    self.sign_in(&key);
                }
            }
            "AUTHORIZE" if bad => {
                self.failed(refusal(&self.app, d["code"].as_i64().unwrap_or(0), d["message"].as_str().unwrap_or_default()));
            }
            "AUTHORIZE" => {
                let code = d["code"].as_str().unwrap_or_default();
                match Key::from_code(&self.app, code, &PROOF.take()) {
                    Ok(key) if key.save().is_ok() => {
                        self.asking = false;
                        post(Event::Linked(None));
                        self.sign_in(&key);
                    }
                    Ok(_) => self.failed(Trouble::Other(tr("the sign-in could not be kept").into())),
                    Err(said) => self.failed(unsigned(&self.app, said)),
                }
            }
            "AUTHENTICATE" if bad => match Key::load().filter(|_| !self.renewed).ok_or(true).and_then(|k| k.renew()) {
                Ok(key) => {
                    self.renewed = true;
                    self.sign_in(&key);
                }
                // Only a lost connection. The next sign-in tries again.
                Err(false) => {}
                Err(true) => {
                    let _ = std::fs::remove_file(Key::path());
                    self.close();
                    self.failed(Trouble::Expired);
                }
            },
            "AUTHENTICATE" => {
                self.me = d["user"]["id"].as_str().unwrap_or_default().into();
                self.ask("GET_VOICE_SETTINGS", json!({}), None);
                self.ask("SUBSCRIBE", json!({}), Some("VOICE_SETTINGS_UPDATE"));
                self.ask("SUBSCRIBE", json!({}), Some("VOICE_CHANNEL_SELECT"));
                self.ask("GET_SELECTED_VOICE_CHANNEL", json!({}), None);
            }
            "SET_VOICE_SETTINGS" => {
                self.sent = self.sent.saturating_sub(1);
                self.refused = bad;
                if bad {
                    self.ask("GET_VOICE_SETTINGS", json!({}), None);
                } else {
                    self.switches(d);
                }
            }
            _ if bad => {}
            "GET_VOICE_SETTINGS" => self.switches(d),
            "GET_SELECTED_VOICE_CHANNEL" => self.enter(d),
            "GET_GUILD" => {
                let Some(room) = self.room.as_mut().filter(|r| d["id"].as_str() == Some(&r.server_id)) else { return };
                room.server = d["name"].as_str().unwrap_or_default().into();
                let (id, icon) = (room.server_id.clone(), d["icon_url"].as_str().and_then(icon_path));
                self.tell();
                if let Some(path) = icon {
                    self.fetch(id, path);
                }
            }
            "DISPATCH" => match event {
                "VOICE_SETTINGS_UPDATE" => self.switches(d),
                "VOICE_CHANNEL_SELECT" => {
                    if let Some(old) = &self.room {
                        let id = old.id.clone();
                        for e in LIVE {
                            self.ask("UNSUBSCRIBE", json!({ "channel_id": id }), Some(e));
                        }
                    }
                    self.leave();
                    if d["channel_id"].is_string() {
                        self.ask("GET_SELECTED_VOICE_CHANNEL", json!({}), None);
                    }
                }
                "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" => {
                    let Some(room) = &mut self.room else { return };
                    let wanted = room.state(d);
                    self.tell();
                    if let Some((id, path)) = wanted {
                        self.fetch(id, path);
                    }
                }
                _ => {
                    if self.room.as_mut().is_some_and(|r| r.live(event, d)) {
                        self.tell();
                    }
                }
            },
            _ => {}
        }
    }

    fn switches(&mut self, d: &Value) {
        if self.sent > 0 {
            // About a moment before the user's last press.
            return;
        }
        let old = self.set;
        self.set = (d["mute"].as_bool().unwrap_or(old.0), d["deaf"].as_bool().unwrap_or(old.1));
        self.show();
    }

    fn show(&mut self) {
        if let Some(room) = &mut self.room {
            (room.muted, room.deaf) = self.set;
            room.refused = self.refused;
            self.tell();
        }
    }

    fn enter(&mut self, d: &Value) {
        let Some(id) = d["id"].as_str() else { return self.leave() };
        let pid = self.pipe.as_ref().and_then(Pipe::owner);
        let path = pid.and_then(app).unwrap_or_default();
        let mut room = Room {
            id: id.into(),
            server_id: d["guild_id"].as_str().unwrap_or_default().into(),
            name: d["name"].as_str().unwrap_or_default().into(),
            me: self.me.clone(),
            muted: self.set.0,
            deaf: self.set.1,
            since: super::ai::now(),
            pids: super::calls::running().into_iter().filter(|r| r.1 == path).map(|r| r.0).collect(),
            path,
            ..Default::default()
        };
        let people = d["voice_states"].as_array().into_iter().flatten();
        let wanted: Vec<_> = people.filter_map(|p| room.state(p)).collect();
        let server = room.server_id.clone();
        self.room = Some(room);
        self.tell();
        for e in LIVE {
            self.ask("SUBSCRIBE", json!({ "channel_id": id }), Some(e));
        }
        if !server.is_empty() {
            self.ask("GET_GUILD", json!({ "guild_id": server }), None);
        }
        for (id, path) in wanted {
            self.fetch(id, path);
        }
    }
}

/// Why the chat app said no while asking.
fn refusal(app: &str, code: i64, said: &str) -> Trouble {
    let low = said.to_lowercase();
    if low.contains("access_denied") || low.contains("cancel") {
        Trouble::Cancelled
    } else if app == APP {
        Trouble::NotLetIn
    } else if code == NO_SUCH_APP || low.contains("client id") || low.contains("invalid_client") {
        Trouble::WrongId
    } else if low.contains("redirect") {
        Trouble::Redirect
    } else {
        Trouble::Other(if said.is_empty() { tr("it said no").into() } else { said.into() })
    }
}

/// Why the code was not turned into a sign-in.
fn unsigned(app: &str, said: Option<String>) -> Trouble {
    match said.as_deref() {
        None => Trouble::Offline,
        Some(_) if app == APP => Trouble::NotLetIn,
        // It asked for a secret, so the app is not a public client.
        Some("invalid_client") => Trouble::NotPublic,
        Some(said) if said.contains("redirect") => Trouble::Redirect,
        Some(said) => Trouble::Other(said.into()),
    }
}

thread_local!(static PROOF: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });

/// Path of a server picture, if it is where pictures should be.
fn icon_path(url: &str) -> Option<String> {
    let path = url.strip_prefix("https://")?.strip_prefix(PICTURES)?.split('?').next()?;
    let name = path.strip_prefix("/icons/")?.rsplit_once('.')?.0;
    name.split('/').all(plain).then(|| format!("/icons/{name}.png?size=64"))
}

/// The sign-in, kept encrypted for this account of this PC.
struct Key {
    access: String,
    renew: String,
    ends: i64,
    /// The app it was made with.
    app: String,
}

/// The user connected the chat app.
pub fn linked() -> bool {
    Key::path().exists()
}

/// Ends the permission and removes what was kept.
pub fn forget() {
    if let Some(key) = Key::load() {
        let _ = web::send(HOST, "/api/oauth2/token/revoke", &[("client_id", &key.app), ("token", &key.access)]);
    }
    let _ = std::fs::remove_file(Key::path());
    // The sign-in itself is in the keychain there, not in the file.
    #[cfg(target_os = "macos")]
    sys::discard();
}

impl Key {
    fn path() -> PathBuf {
        crate::config::Config::path().with_file_name("voice.key")
    }

    fn read(answer: &[u8], app: &str) -> Option<Self> {
        let v: Value = serde_json::from_slice(answer).ok()?;
        Some(Self {
            access: v["access_token"].as_str()?.into(),
            renew: v["refresh_token"].as_str().unwrap_or_default().into(),
            ends: super::ai::now() + v["expires_in"].as_i64().unwrap_or(0),
            app: app.into(),
        })
    }

    /// The error is what the service said, or nothing if it was not reached.
    fn from_code(app: &str, code: &str, proof: &str) -> std::result::Result<Self, Option<String>> {
        let form = [
            ("grant_type", "authorization_code"), ("client_id", app), ("code", code),
            ("code_verifier", proof), ("redirect_uri", BACK),
        ];
        let answer = web::send(HOST, "/api/oauth2/token", &form).map_err(|_| None)?;
        Self::read(&answer, app).ok_or_else(|| {
            let v: Value = serde_json::from_slice(&answer).unwrap_or_default();
            let said = v["error_description"].as_str().or(v["error"].as_str());
            Some(said.unwrap_or(tr("signing in did not work")).into())
        })
    }

    /// The error is true when the service itself said no.
    fn renew(&self) -> std::result::Result<Self, bool> {
        let form = [("grant_type", "refresh_token"), ("client_id", &*self.app), ("refresh_token", &*self.renew)];
        let answer = web::send(HOST, "/api/oauth2/token", &form).map_err(|_| false)?;
        let key = Self::read(&answer, &self.app).ok_or(true)?;
        key.save().map_err(|_| false)?;
        Ok(key)
    }

    fn save(&self) -> std::io::Result<()> {
        let text = json!([self.access, self.renew, self.ends, self.app]).to_string();
        std::fs::create_dir_all(Self::path().parent().unwrap())?;
        keep(&Self::path(), text.as_bytes())
    }

    fn load() -> Option<Self> {
        Self::parse(&kept(&Self::path())?)
    }

    fn parse(text: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(text).ok()?;
        // One kept before apps could differ was made with the built-in one.
        let app = v[3].as_str().unwrap_or(APP).into();
        Some(Self { access: v[0].as_str()?.into(), renew: v[1].as_str()?.into(), ends: v[2].as_i64()?, app })
    }
}

/// Random word that proves the code was asked for here.
fn secret() -> String {
    let mut bytes = [0u8; 48];
    random(&mut bytes);
    base64(&bytes)
}

fn challenge(proof: &str) -> String {
    base64(&sha256(proof.as_bytes()))
}

/// The kind that is safe in addresses, without padding.
fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - part.len()));
        for i in 0..=part.len() {
            out.push(SIGNS[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// Takes whole messages off the front. `None` if this cannot be the chat app.
fn frames(got: &mut Vec<u8>) -> Option<Vec<(u32, Value)>> {
    let mut out = vec![];
    while got.len() >= 8 {
        let word = |i: usize| u32::from_le_bytes(got[i..i + 4].try_into().unwrap());
        let (op, size) = (word(0), word(4) as usize);
        if size > 4 << 20 {
            return None;
        }
        if got.len() < 8 + size {
            break;
        }
        out.push((op, serde_json::from_slice(&got[8..8 + size]).ok()?));
        got.drain(..8 + size);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_and_deafen_work_as_in_the_chat_app() {
        assert_eq!(press((false, false), false), (true, false));
        assert_eq!(press((true, false), false), (false, false));
        assert_eq!(press((false, false), true), (false, true));
        // Hearing again leaves the microphone as it was.
        assert_eq!(press((true, true), true), (true, false));
        // Speaking again also means hearing again, muted before or not.
        assert_eq!(press((true, true), false), (false, false));
        assert_eq!(press((false, true), false), (false, false));
        assert!(is(&format!(r"C:\x\{}PTB.exe", name())) && !is(r"C:\x\other.exe"));
    }

    fn someone(id: &str, muted: bool) -> Value {
        json!({ "nick": "Sam", "user": { "id": id, "username": "sam1", "avatar": "ab12" },
                "voice_state": { "mute": false, "self_mute": muted, "deaf": false, "self_deaf": false } })
    }

    #[test]
    fn follows_people_and_talking() {
        let mut r = Room::default();
        assert_eq!(r.state(&someone("7", false)), Some(("7".into(), "/avatars/7/ab12.png?size=64".into())));
        // Known already, so the picture is not fetched again.
        assert_eq!(r.state(&someone("7", false)), None);
        assert!(r.live("SPEAKING_START", &json!({ "user_id": "7" })));
        assert!(!r.live("SPEAKING_START", &json!({ "user_id": "7" })));
        assert!(!r.live("SPEAKING_START", &json!({ "user_id": "stranger" })));
        assert!(r.people[0].talking);
        r.state(&someone("7", true));
        assert!(r.people[0].muted && !r.people[0].talking);
        assert!(r.live("VOICE_STATE_DELETE", &json!({ "user": { "id": "7" } })));
        assert!(r.people.is_empty());
    }

    #[test]
    fn odd_ids_never_reach_an_address() {
        let mut r = Room::default();
        assert_eq!(r.state(&someone("../x", false)), None);
        assert_eq!(icon_path("https://cdn.discordapp.com/icons/12/a_9.webp?size=128").as_deref(), Some("/icons/12/a_9.png?size=64"));
        assert_eq!(icon_path("https://elsewhere.example/icons/12/a.png"), None);
        assert_eq!(icon_path("https://cdn.discordapp.com/icons/../a.png"), None);
    }

    #[test]
    fn messages_may_arrive_in_pieces() {
        let mut raw = vec![1, 0, 0, 0, 7, 0, 0, 0];
        raw.extend(b"{\"a\":1}");
        let whole = raw.clone();
        raw.extend(&whole[..10]);
        assert_eq!(frames(&mut raw), Some(vec![(1, json!({ "a": 1 }))]));
        raw.extend(&whole[10..]);
        assert_eq!(frames(&mut raw), Some(vec![(1, json!({ "a": 1 }))]));
        assert!(raw.is_empty());
        assert_eq!(frames(&mut vec![0xff; 12]), None);
    }

    #[test]
    fn proof_matches_the_standard_example() {
        // From RFC 7636, appendix B.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_ne!(secret(), secret());
        assert_eq!(secret().len(), 64);
    }

    #[test]
    fn a_sign_in_remembers_its_app() {
        let old = Key::parse(br#"["a","r",5]"#).unwrap();
        assert_eq!((old.access.as_str(), old.ends, old.app.as_str()), ("a", 5, APP));
        assert_eq!(Key::parse(br#"["a","r",5,"123456789012345678"]"#).unwrap().app, "123456789012345678");
        assert!(Key::parse(b"keychain").is_none());
    }

    #[test]
    fn a_refusal_is_understood() {
        // Said by the chat app and its service on 2026-12-23.
        assert_eq!(refusal("1", 4000, "Invalid Client ID"), Trouble::WrongId);
        assert_eq!(unsigned("1", Some("invalid_client".into())), Trouble::NotPublic);
        assert_eq!(unsigned("1", Some("Invalid \"redirect_uri\" in request.".into())), Trouble::Redirect);
        // Whoever says no or is offline needs no app of their own.
        assert_eq!(refusal(APP, 5000, "OAuth2 Error: access_denied: The resource owner denied the request"), Trouble::Cancelled);
        assert_eq!(unsigned(APP, None), Trouble::Offline);
        assert_eq!(refusal(APP, 5000, "OAuth2 Error: invalid_scope"), Trouble::NotLetIn);
        assert_eq!(refusal("1", 0, "Busy"), Trouble::Other("Busy".into()));
    }

    #[cfg(windows)]
    #[test]
    fn sign_in_is_sealed() {
        use super::sys::sealed;
        let locked = sealed(b"token", true).unwrap();
        assert!(!locked.windows(5).any(|w| w == b"token"));
        assert_eq!(sealed(&locked, false).unwrap(), b"token");
    }
}
