//! Plugins: folders with a `plugin.json` that names a program. The island runs
//! it now and then, reads the card it prints as JSON, and draws that. They are
//! programs of others with all the rights of the user, so none runs before the
//! user has switched it on, having seen the command.

use super::ai::visible;
use super::clips::What as Copied;
use super::{picture, post, store, Event};
use crate::config::Config;
use crate::i18n::{fill, tr};
use crate::views::menu::Pick;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io, thread};

#[cfg_attr(windows, path = "../windows/sources/plugins.rs")]
// A Mac ends programs the same way.
#[cfg_attr(unix, path = "../linux/sources/plugins.rs")]
mod sys;
use sys::Group;
#[path = "knobs.rs"]
pub mod knobs;
use knobs::{Choice, Field, Kind};

/// A run that takes longer is ended.
const LIMIT: Duration = Duration::from_secs(10);
/// More output than this is not read.
const MUCH: usize = 65536;
/// Seconds between two runs: at least, unless told, and at most.
const EVERY: (u64, u64, u64) = (5, 60, 86400);
/// One that keeps failing is tried again after this long at most.
const LATER: Duration = Duration::from_secs(600);
/// Its last card stays through fewer failures than this in a row.
const PATIENCE: u32 = 3;
/// Longest command that fits in the settings, where the user agrees to it.
pub(super) const SHOWN: f32 = 60.0;
/// What this system is called in a manifest.
pub(super) const SYSTEM: &str = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" };
pub const LINES: usize = 2;
pub const ACTIONS: usize = 3;

/// A square picture: premultiplied BGRA, and its side.
pub type Logo = Arc<(Vec<u8>, u32)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: String,
    pub label: String,
    /// If set, a click opens this address of the web and does not run the command.
    pub url: String,
}

/// What a plugin wants to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    pub title: String,
    pub text: String,
    /// Shown whole, over as many lines as it needs.
    pub long: String,
    /// For the small pill.
    pub bar: String,
    pub lines: Vec<String>,
    pub actions: Vec<Action>,
    pub tint: Option<[u8; 3]>,
    pub icon: String,
    /// That of the plugin, not of this card.
    pub logo: Option<Logo>,
    /// On the closed island too.
    pub live: bool,
    /// Runs, but has nothing to show now.
    pub hidden: bool,
    /// More options for its settings, by the id of the setting.
    pub options: BTreeMap<String, Vec<Choice>>,
    /// Opened when the card is clicked, if it is set.
    pub url: String,
    /// Small value shown on the card (e.g. "72%").
    pub badge: String,
    /// 0.0-1.0 progress, negative means none.
    pub progress: f32,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            name: String::new(),
            title: String::new(),
            text: String::new(),
            long: String::new(),
            bar: String::new(),
            lines: Vec::new(),
            actions: Vec::new(),
            tint: None,
            icon: String::new(),
            logo: None,
            live: false,
            hidden: false,
            options: BTreeMap::new(),
            url: String::new(),
            badge: String::new(),
            progress: -1.0,
        }
    }
}

/// What came of a run.
#[derive(Debug, PartialEq)]
pub enum What {
    Card(Box<Card>),
    /// It has nothing to show now.
    Nothing,
    /// It failed. What it showed may stay for a while.
    Failed,
}

#[derive(Debug)]
pub struct News {
    pub id: String,
    stamp: u64,
    pub what: What,
}

/// What a plugin says about itself. Nobody checked it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub text: String,
    pub author: String,
    pub version: String,
    /// Always starts with https.
    pub website: Option<String>,
    /// Its developer updates it, not Skylight.
    pub own: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    None,
    /// A maintainer looked at it, see `store`.
    Checked,
    /// It calls itself one of Skylight's, and nobody checked that.
    Doubt,
}

/// What is on the right of one.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Do { text: String, main: bool, pick: Pick },
    Say(String),
}

/// One as the settings show it.
pub struct Listed {
    pub id: String,
    pub name: String,
    pub about: About,
    pub logo: Option<Logo>,
    pub on: bool,
    /// None when it cannot be switched on.
    pub command: Option<Vec<String>>,
    pub settings: Vec<Field>,
    /// On the page with its settings, so it does not lead there.
    pub alone: bool,
    /// Its command, or what is wrong.
    pub note: String,
    pub mark: Mark,
    pub act: Option<Act>,
    /// In the list of others, so without a switch.
    pub offered: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Plugin {
    id: String,
    name: String,
    command: Vec<String>,
    folder: PathBuf,
    every: Duration,
    logo: Option<Logo>,
    settings: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    Start(String),
    Slow,
    Much,
    Code(Option<i32>),
    Junk,
}

impl Trouble {
    fn say(&self) -> String {
        match self {
            Self::Start(e) => fill(tr("Could not start: {e}"), &[("e", e)]),
            Self::Slow => tr("Stopped, as it took longer than 10 seconds").into(),
            Self::Much => tr("Stopped, as it printed more than 64 KB").into(),
            Self::Code(Some(code)) => fill(tr("Failed with code {code}"), &[("code", code)]),
            Self::Code(None) => tr("Failed").into(),
            Self::Junk => tr("What it printed is not a card").into(),
        }
    }
}

// Reading what is there.

/// Where plugins are put.
pub fn folder() -> PathBuf {
    Config::path().with_file_name("plugins")
}

/// The commands the user agreed to, by plugin.
type Agreed = BTreeMap<String, Vec<String>>;

fn agreed_file() -> PathBuf {
    Config::path().with_file_name("plugins.json")
}

pub(super) fn words(v: &Value) -> Option<Vec<String>> {
    let all: Option<Vec<String>> = v.as_array()?.iter().map(|w| w.as_str().map(Into::into)).collect();
    all.filter(|w| w.first().is_some_and(|p| !p.trim().is_empty()))
}

fn agreed(file: &Path) -> Agreed {
    let read = fs::read(file).ok().and_then(|t| serde_json::from_slice::<Value>(&t).ok());
    let all = read.as_ref().and_then(Value::as_object).into_iter().flatten();
    all.filter_map(|(id, command)| Some((id.clone(), words(command)?))).collect()
}

fn agree(file: &Path, all: &Agreed) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("json.new");
    fs::write(&new, serde_json::to_vec_pretty(&json!(all))?)?;
    fs::rename(new, file)
}

/// The start of `text` on one line, without characters that hide or reorder.
pub fn plain(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut cut: String = line.chars().take(most).collect();
    if cut.len() < line.len() {
        cut.push('\u{2026}');
    }
    visible(&cut)
}

/// A text of several lines, each as `plain` as that. As much as the open island scrolls through.
pub fn whole(text: &str) -> String {
    const MOST: usize = 4000;
    let mut all = String::new();
    for line in text.trim().lines().map(|l| plain(l, MOST)) {
        // One empty line in a row is enough.
        if !(line.is_empty() && all.ends_with("\n\n")) {
            all.push_str(&line);
            all.push('\n');
        }
    }
    let all = all.trim_end();
    match all.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}\u{2026}", &all[..end]),
        None => all.into(),
    }
}

/// The command as one line.
pub(super) fn shown(command: &[String]) -> String {
    let quoted = command.iter().map(|w| {
        if w.is_empty() || w.contains(|c: char| c.is_whitespace() || c == '"') { format!("{w:?}") } else { w.clone() }
    });
    visible(&quoted.collect::<Vec<_>>().join(" "))
}

/// The command for this system.
fn named(v: &Value) -> &Value {
    if v["command"].is_object() { &v["command"][SYSTEM] } else { &v["command"] }
}

fn json(text: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice(text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text))
}

/// The command in a manifest.
pub(super) fn command(text: &[u8]) -> Option<Vec<String>> {
    words(named(&json(text).ok()?))
}

/// Whether a name makes one think of Skylight itself.
pub(super) fn poses(name: &str) -> bool {
    let letters: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    letters.contains("skylight")
}

/// Reads the manifest of the plugin in `folder`.
fn manifest(id: &str, folder: &Path, text: &[u8]) -> (String, Result<Plugin, &'static str>) {
    let Ok(v) = json(text) else {
        return (plain(id, 40), Err("Its plugin.json has a mistake in it"));
    };
    let name = v["name"].as_str().map(|n| plain(n, 40)).filter(|n| !n.is_empty()).unwrap_or(plain(id, 40));
    let command = named(&v);
    if v["command"].is_object() && command.is_null() {
        return (name, Err("Not made for this system"));
    }
    let Some(command) = words(command) else {
        return (name, Err("Its plugin.json names no command"));
    };
    // Agreeing to half a command would be no agreement.
    if crate::settings::units(&shown(&command)) > SHOWN {
        return (name, Err("Its command is too long to show here"));
    }
    let every = Duration::from_secs(v["interval"].as_u64().unwrap_or(EVERY.1).clamp(EVERY.0, EVERY.2));
    (name.clone(), Ok(Plugin { id: id.into(), name, command, folder: folder.into(), every, logo: None, settings: knobs::fields(&v) }))
}

/// What the manifest tells about the plugin. Whatever is wrong with it is left out.
pub(super) fn about(v: &Value) -> About {
    let get = |what: &str, most| v[what].as_str().map(|t| plain(t, most)).unwrap_or_default();
    // Opening anything else could start a program.
    let website = v["website"].as_str().filter(|w| {
        w.len() <= 200 && w.strip_prefix("https://").is_some_and(|rest| !rest.is_empty()) && w.bytes().all(|b| b.is_ascii_graphic())
    });
    About { text: get("description", 120), author: get("author", 40), version: get("version", 16), website: website.map(Into::into), own: false }
}

/// The logo in the folder of a plugin. Kept until the file changes, as the
/// settings ask for it often.
fn logo(folder: &Path) -> Option<Logo> {
    type Kept = BTreeMap<PathBuf, (Option<SystemTime>, u64, Option<Logo>)>;
    static KEPT: Mutex<Kept> = Mutex::new(BTreeMap::new());
    let file = folder.join("logo.png");
    let about = fs::metadata(&file).ok()?;
    let (when, size) = (about.modified().ok(), about.len());
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = kept.get(&file).filter(|k| (k.0, k.1) == (when, size)) {
        return known.2.clone();
    }
    let logo = picture::logo(&file).map(Arc::new);
    kept.insert(file, (when, size, logo.clone()));
    logo
}

struct Found {
    id: String,
    name: String,
    about: About,
    logo: Option<Logo>,
    /// What is wrong, if it cannot be switched on.
    plugin: Result<Plugin, &'static str>,
}

/// Every plugin in `folder`.
fn find(folder: &Path) -> Vec<Found> {
    let mut all: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| {
        let id = entry.file_name().into_string().ok().filter(|id| !id.starts_with('.'))?;
        let mut text = vec![];
        fs::File::open(entry.path().join("plugin.json")).ok()?.take(MUCH as u64).read_to_end(&mut text).ok()?;
        let (name, plugin) = manifest(&id, &entry.path(), &text);
        let logo = logo(&entry.path());
        let plugin = plugin.map(|p| Plugin { logo: logo.clone(), ..p });
        Some(Found { id, name, about: about(&json(&text).unwrap_or_default()), logo, plugin })
    }).collect();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

/// Reads what a plugin printed. None if it is not a card.
/// An address of the web, or nothing. Anything else could start a program.
fn web(v: &Value) -> String {
    v.as_str().and_then(|u| Copied::Text(u.into()).link().map(String::from)).unwrap_or_default()
}

fn card(name: &str, text: &str) -> Option<Card> {
    let v: Value = serde_json::from_str(text).ok().filter(Value::is_object)?;
    let get = |what: &str, most| v[what].as_str().map(|t| plain(t, most)).unwrap_or_default();
    let list = |what: &str| v[what].as_array().cloned().unwrap_or_default();
    let title = Some(get("title", 120)).filter(|t| !t.is_empty()).unwrap_or(name.into());
    Some(Card {
        name: name.into(),
        text: get("text", 200),
        long: v["long"].as_str().map(whole).unwrap_or_default(),
        bar: Some(get("bar", 40)).filter(|t| !t.is_empty()).unwrap_or(title.clone()),
        title,
        lines: list("lines").iter().filter_map(|l| Some(plain(l.as_str()?, 200))).filter(|l| !l.is_empty()).take(LINES).collect(),
        actions: list("actions").iter().filter_map(|a| {
            let id = a["id"].as_str().filter(|id| !id.is_empty() && !id.contains('\0'))?;
            let label = a["label"].as_str().map(|l| plain(l, 24)).filter(|l| !l.is_empty());
            Some(Action { id: id.into(), label: label.unwrap_or(plain(id, 24)), url: web(&a["url"]) })
        }).take(ACTIONS).collect(),
        tint: v["color"].as_str().and_then(crate::theme::unhex),
        icon: get("icon", 20),
        logo: None,
        live: v["live"] == true,
        hidden: v["hidden"] == true,
        options: v["options"].as_object().into_iter().flatten().map(|(id, all)| (id.clone(), knobs::options(all))).collect(),
        url: web(&v["url"]),
        badge: get("badge", 40),
        progress: v["progress"].as_f64().map(|p| (p as f32).clamp(0.0, 1.0)).unwrap_or(-1.0),
    })
}

// Running one.

/// Ends a run from another thread.
#[derive(Default)]
struct Stop(Mutex<(bool, Option<Group>)>);

impl Stop {
    fn lock(&self) -> MutexGuard<'_, (bool, Option<Group>)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts the program, unless it was called off. Whoever ends it meanwhile
    /// waits, so none slips through.
    fn start(&self, command: &mut Command) -> io::Result<Child> {
        let mut me = self.lock();
        if me.0 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let child = command.spawn()?;
        me.1 = Some(Group::of(&child));
        Ok(child)
    }

    fn halt(&self) {
        let mut me = self.lock();
        me.0 = true;
        if let Some(group) = me.1.take() {
            group.kill();
        }
    }

    /// The program is done. Others it started go too, unless they may stay.
    fn done(&self, stay: bool) {
        if let Some(group) = self.lock().1.take() {
            if stay { group.leave() } else { group.kill() }
        }
    }
}

/// Runs the program of a plugin and returns what it printed.
fn output(plugin: &Plugin, action: Option<&str>, stop: &Stop, limit: Duration) -> Result<Vec<u8>, Trouble> {
    let program = Path::new(&plugin.command[0]);
    // A bare name is looked up as usual, a path starts at the plugin.
    let program = if program.components().count() > 1 { plugin.folder.join(program) } else { program.into() };
    let mut command = Command::new(program);
    command.args(&plugin.command[1..]).current_dir(&plugin.folder);
    command.env("SKYLIGHT_PLUGIN_ID", &plugin.id).env("SKYLIGHT_PLUGIN_DIR", &plugin.folder);
    match action {
        Some(action) => command.env("SKYLIGHT_ACTION", action),
        None => command.env_remove("SKYLIGHT_ACTION"),
    };
    // Not in its arguments, which every program could see.
    if plugin.settings.is_empty() {
        command.env_remove("SKYLIGHT_SETTINGS");
    } else {
        command.env("SKYLIGHT_SETTINGS", Value::Object(knobs::values(&plugin.id, &plugin.settings)).to_string());
    }
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    sys::prepare(&mut command);
    let start = Instant::now();
    let mut child = stop.start(&mut command).map_err(|e| Trouble::Start(e.to_string()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = json!({
            "id": plugin.id,
            "name": plugin.name,
            "dir": plugin.folder.to_string_lossy(),
            "action": action.unwrap_or(""),
        });
        use std::io::Write;
        let _ = stdin.write_all(input.to_string().as_bytes());
    }
    let text = Arc::new(Mutex::new(vec![]));
    let (open, closed) = channel::<()>();
    if let Some(mut pipe) = child.stdout.take() {
        let text = text.clone();
        thread::spawn(move || {
            let (_open, mut part) = (open, [0u8; 4096]);
            while let Ok(read @ 1..) = pipe.read(&mut part) {
                let mut text = text.lock().unwrap_or_else(|e| e.into_inner());
                text.extend_from_slice(&part[..read]);
                if text.len() > MUCH {
                    break;
                }
            }
        });
    }
    let much = || text.lock().unwrap_or_else(|e| e.into_inner()).len() > MUCH;
    let mut pause = Duration::from_millis(4);
    let ended = loop {
        if much() {
            break Err(Trouble::Much);
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Err(_) => break Err(Trouble::Code(None)),
            Ok(None) if start.elapsed() >= limit => break Err(Trouble::Slow),
            Ok(None) => thread::sleep(pause),
        }
        pause = (pause * 2).min(Duration::from_millis(60));
    };
    // What a button opened, such as a browser, stays.
    stop.done(ended.is_ok() && action.is_some());
    if ended.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let status = ended?;
    // That may hold on to the output, so the end of it is not waited for long.
    let _ = closed.recv_timeout(Duration::from_millis(300));
    if much() {
        return Err(Trouble::Much);
    }
    if !status.success() {
        return Err(Trouble::Code(status.code()));
    }
    let text = std::mem::take(&mut *text.lock().unwrap_or_else(|e| e.into_inner()));
    Ok(text)
}

/// None when a button did its work and had nothing to say.
fn run(plugin: &Plugin, action: Option<&str>, stop: &Stop, limit: Duration) -> Result<Option<Card>, Trouble> {
    let text = output(plugin, action, stop, limit)?;
    let text = String::from_utf8_lossy(&text);
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() && action.is_some() {
        return Ok(None);
    }
    let card = card(&plugin.name, text).ok_or(Trouble::Junk)?;
    Ok(Some(Card { logo: plugin.logo.clone(), ..card }))
}

// Running all of them.

struct Job {
    plugin: Plugin,
    /// Tells this from one of the same name that was switched off since.
    stamp: u64,
    next: Instant,
    /// Set while it runs.
    stop: Option<Arc<Stop>>,
    /// A button that was clicked.
    action: Option<String>,
    /// A setting changed, so it runs again at once.
    again: bool,
    /// What its last card added to its settings.
    options: BTreeMap<String, Vec<Choice>>,
    fails: u32,
    trouble: Option<Trouble>,
}

#[derive(Default)]
struct Jobs {
    all: Vec<Job>,
    stamps: u64,
    /// The thread that starts them is there.
    awake: bool,
    /// The island quits.
    over: bool,
}

struct Host {
    jobs: Mutex<Jobs>,
    changed: Condvar,
    limit: Duration,
    tell: Box<dyn Fn(News) + Send + Sync>,
}

/// How long to wait after this many failures in a row.
fn wait(every: Duration, fails: u32) -> Duration {
    every.saturating_mul(1 << fails.min(7)).min(LATER.max(every))
}

impl Host {
    fn new(limit: Duration, tell: Box<dyn Fn(News) + Send + Sync>) -> Arc<Self> {
        Arc::new(Self { jobs: Mutex::default(), changed: Condvar::new(), limit, tell })
    }

    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs these and no others. Those that run already go on.
    fn sync(self: &Arc<Self>, wanted: Vec<Plugin>) {
        let mut jobs = self.lock();
        if jobs.over {
            return;
        }
        jobs.all.retain(|job| {
            let stays = wanted.contains(&job.plugin);
            if let Some(stop) = job.stop.as_ref().filter(|_| !stays) {
                stop.halt();
            }
            stays
        });
        for plugin in wanted {
            if jobs.all.iter().all(|j| j.plugin.id != plugin.id) {
                jobs.stamps += 1;
                let stamp = jobs.stamps;
                jobs.all.push(Job { plugin, stamp, next: Instant::now(), stop: None, action: None, again: false, options: BTreeMap::new(), fails: 0, trouble: None });
            }
        }
        if !jobs.all.is_empty() && !jobs.awake {
            jobs.awake = true;
            let me = self.clone();
            thread::spawn(move || me.keep());
        }
        self.changed.notify_all();
    }

    /// Starts each when it is time, until none is left.
    fn keep(self: Arc<Self>) {
        let mut jobs = self.lock();
        while !jobs.over && !jobs.all.is_empty() {
            let now = Instant::now();
            let mut next: Option<Instant> = None;
            for job in jobs.all.iter_mut().filter(|j| j.stop.is_none()) {
                if job.next > now {
                    next = Some(next.map_or(job.next, |n| n.min(job.next)));
                    continue;
                }
                let stop = Arc::new(Stop::default());
                job.stop = Some(stop.clone());
                job.again = false;
                let (me, plugin, stamp, action) = (self.clone(), job.plugin.clone(), job.stamp, job.action.take());
                // Its own thread, so a slow one holds up no other.
                thread::spawn(move || {
                    let came = run(&plugin, action.as_deref(), &stop, me.limit);
                    me.ran(stamp, came);
                });
            }
            jobs = match next {
                Some(at) => self.changed.wait_timeout(jobs, at - now).unwrap_or_else(|e| e.into_inner()).0,
                None => self.changed.wait(jobs).unwrap_or_else(|e| e.into_inner()),
            };
        }
        jobs.awake = false;
    }

    fn ran(&self, stamp: u64, came: Result<Option<Card>, Trouble>) {
        let mut jobs = self.lock();
        // Switched off meanwhile.
        let Some(job) = jobs.all.iter_mut().find(|j| j.stamp == stamp) else { return };
        job.stop = None;
        let now = Instant::now();
        let what = match came {
            Ok(card) => {
                (job.fails, job.trouble) = (0, None);
                job.next = now + job.plugin.every;
                let card = card.map(|mut card| {
                    job.options = std::mem::take(&mut card.options);
                    card
                });
                match card {
                    Some(card) if card.hidden => Some(What::Nothing),
                    Some(card) => Some(What::Card(Box::new(card))),
                    None => {
                        // See what the button changed.
                        job.next = now;
                        None
                    }
                }
            }
            Err(trouble) => {
                job.fails += 1;
                job.trouble = Some(trouble);
                job.next = now + wait(job.plugin.every, job.fails);
                Some(if job.fails >= PATIENCE { What::Nothing } else { What::Failed })
            }
        };
        if job.action.is_some() || job.again {
            job.next = now;
        }
        if let Some(what) = what {
            (self.tell)(News { id: job.plugin.id.clone(), stamp, what });
        }
        self.changed.notify_all();
    }

    fn click(&self, id: &str, action: &str) {
        let mut jobs = self.lock();
        if let Some(job) = jobs.all.iter_mut().find(|j| j.plugin.id == id) {
            job.action = Some(action.into());
            job.next = Instant::now();
            self.changed.notify_all();
        }
    }

    /// Runs it now, as what it goes by changed.
    fn again(&self, id: &str) {
        if let Some(job) = self.lock().all.iter_mut().find(|j| j.plugin.id == id) {
            (job.again, job.next) = (true, Instant::now());
            self.changed.notify_all();
        }
    }

    fn stop(&self) {
        let mut jobs = self.lock();
        jobs.over = true;
        for stop in jobs.all.drain(..).filter_map(|j| j.stop) {
            stop.halt();
        }
        self.changed.notify_all();
    }
}

static HOST: OnceLock<Arc<Host>> = OnceLock::new();

/// Runs the plugins that are switched on, as their folders are now. Without
/// any it starts nothing.
pub fn sync() {
    let agreed = agreed(&agreed_file());
    if agreed.is_empty() && HOST.get().is_none() {
        return;
    }
    let on = find(&folder()).into_iter().filter_map(|p| p.plugin.ok()).filter(|p| agreed.get(&p.id) == Some(&p.command));
    HOST.get_or_init(|| Host::new(LIMIT, Box::new(|news| post(Event::Plugin(news))))).sync(on.collect());
}

/// Ends them all, for good.
pub fn stop() {
    if let Some(host) = HOST.get() {
        host.stop();
    }
}

/// A button on the card of `id` was clicked. One called `settings` leads to
/// those in the window, if it has any there.
pub fn click(id: &str, action: &str) {
    let Some(host) = HOST.get() else { return };
    if action == "settings" && host.lock().all.iter().any(|j| j.plugin.id == id && !j.plugin.settings.is_empty()) {
        return post(Event::PluginSettings(id.into()));
    }
    host.click(id, action);
}

/// Changes a setting of `id`. The plugin hears of it once that is `done`.
pub fn set(id: &str, field: &Field, value: Value, done: bool) -> io::Result<()> {
    knobs::set(id, field, value, done)?;
    if let Some(host) = HOST.get().filter(|_| done) {
        host.again(id);
    }
    Ok(())
}

/// Whether it is switched on.
pub fn runs(id: &str) -> bool {
    HOST.get().is_some_and(|h| h.lock().all.iter().any(|j| j.plugin.id == id))
}

/// False for news that was on its way when its plugin was switched off.
pub fn fresh(news: &News) -> bool {
    HOST.get().is_some_and(|h| h.lock().all.iter().any(|j| j.stamp == news.stamp))
}

/// All plugins, for the settings.
pub fn list() -> Vec<Listed> {
    let agreed = agreed(&agreed_file());
    let (mark, act, offered) = (Mark::None, None, false);
    let mut all: Vec<_> = find(&folder()).into_iter().map(|Found { id, name, about, logo, plugin }| match plugin {
        Ok(p) => {
            let on = agreed.get(&id) == Some(&p.command);
            let mut settings = p.settings;
            if let Some(job) = HOST.get().map(|h| h.lock()).as_ref().and_then(|jobs| jobs.all.iter().find(|j| j.plugin.id == id)) {
                for f in &mut settings {
                    if let (Kind::Choice(all), Some(more)) = (&mut f.kind, job.options.get(&f.id)) {
                        all.extend(more.iter().filter(|m| !all.iter().any(|o| o.0 == m.0)).cloned().collect::<Vec<_>>());
                        all.truncate(knobs::OPTIONS);
                    }
                }
            }
            let trouble = HOST.get().filter(|_| on).and_then(|h| {
                h.lock().all.iter().find(|j| j.plugin.id == id)?.trouble.as_ref().map(Trouble::say)
            });
            let note = trouble.unwrap_or_else(|| fill(tr("Runs {command}"), &[("command", &shown(&p.command))]));
            Listed { id, name, about, logo, on, command: Some(p.command), settings, alone: false, note, mark, act: act.clone(), offered }
        }
        Err(why) => Listed { id, name, about, logo, on: false, command: None, settings: vec![], alone: false, note: tr(why).into(), mark, act: act.clone(), offered },
    }).collect();
    store::judge(&mut all);
    all
}

/// Switches a plugin on or off. `command` is what the user saw, so one that
/// changed since stays off.
pub fn switch(id: &str, command: Vec<String>) -> io::Result<()> {
    {
        let _pen = pen();
        flip(&agreed_file(), id, command)?;
    }
    sync();
    Ok(())
}

/// Held while the file of agreements is changed.
fn pen() -> MutexGuard<'static, ()> {
    static PEN: Mutex<()> = Mutex::new(());
    PEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Switches a plugin on for exactly this command, or off. `sync` is up to the caller.
pub(super) fn allow(id: &str, command: Option<Vec<String>>) -> io::Result<()> {
    let _pen = pen();
    let file = agreed_file();
    let mut all = agreed(&file);
    let was = match command {
        Some(command) => all.insert(id.into(), command.clone()).as_ref() == Some(&command),
        None => all.remove(id).is_none(),
    };
    if was { Ok(()) } else { agree(&file, &all) }
}

fn flip(file: &Path, id: &str, command: Vec<String>) -> io::Result<()> {
    let mut all = agreed(file);
    if all.get(id) == Some(&command) {
        all.remove(id);
    } else {
        all.insert(id.into(), command);
    }
    agree(file, &all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    const SOON: Duration = Duration::from_secs(8);

    fn temp(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("skylight-plugins-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn command(windows: &[&str], unix: &[&str]) -> Vec<String> {
        (if cfg!(windows) { windows } else { unix }).iter().map(|w| w.to_string()).collect()
    }

    /// One that prints the file `card.json` in its folder.
    fn prints(folder: &Path, id: &str) -> Plugin {
        let command = command(&["cmd", "/C", "type", "card.json"], &["cat", "card.json"]);
        Plugin { id: id.into(), name: id.into(), command, folder: folder.into(), every: Duration::from_secs(60), logo: None, settings: vec![] }
    }

    #[test]
    fn a_program_gets_its_settings() {
        let command = command(&["cmd", "/C", "echo %SKYLIGHT_SETTINGS%"], &["sh", "-c", "echo \"$SKYLIGHT_SETTINGS\""]);
        let settings = knobs::fields(&json!({ "settings": [
            { "id": "title", "type": "text", "label": "T", "default": "Hello" }, { "id": "live", "type": "switch", "label": "L", "default": true },
        ] }));
        let plugin = Plugin { command, settings, ..prints(&temp("settings"), "test-has-none-kept") };
        let card = run(&plugin, None, &Stop::default(), SOON).unwrap().unwrap();
        assert_eq!((card.title.as_str(), card.live), ("Hello", true));
    }

    #[test]
    fn a_long_text_keeps_its_lines() {
        assert_eq!(whole(" a  b\r\n\n\n\nc\u{202e}\n"), "a b\n\nc\u{25a1}");
        assert_eq!(whole(&"y ".repeat(5000)).chars().count(), 4001);
        assert_eq!(whole(&"y\n".repeat(5000)).chars().count(), 4001);
        assert_eq!(card("p", r#"{ "long": "a\nb" }"#).unwrap().long, "a\nb");
    }

    #[test]
    fn a_card_can_add_options() {
        let all = card("p", r#"{ "options": { "mic": ["A", { "id": "b", "label": "B" }], "odd": 5 } }"#).unwrap().options;
        assert_eq!(all["mic"], [("A".into(), "A".into()), ("b".into(), "B".into())]);
        assert!(all["odd"].is_empty());
    }

    /// One that waits half a minute, in a program started by its program.
    fn hangs(folder: &Path, id: &str) -> Plugin {
        let command = command(&["cmd", "/C", "ping -n 30 127.0.0.1"], &["sh", "-c", "sleep 30; true"]);
        Plugin { command, ..prints(folder, id) }
    }

    fn host(limit: Duration) -> (Arc<Host>, Receiver<News>) {
        let (send, get) = channel();
        let send = Mutex::new(send);
        (Host::new(limit, Box::new(move |n| { let _ = send.lock().unwrap().send(n); })), get)
    }

    fn read(text: &str) -> (String, Result<Plugin, &'static str>) {
        manifest("my-plugin", Path::new("x"), text.as_bytes())
    }

    #[test]
    fn a_manifest_names_a_command_for_this_system() {
        let (name, plugin) = read(r#"{"name": "Mine", "command": ["python", "main.py"]}"#);
        let plugin = plugin.unwrap();
        assert_eq!((name.as_str(), plugin.every), ("Mine", Duration::from_secs(60)));
        assert_eq!(plugin.command, ["python", "main.py"]);
        let each = r#"{"command": {"windows": ["w"], "macos": ["m"], "linux": ["l"]}}"#;
        let (name, plugin) = read(each);
        let own = if cfg!(windows) { "w" } else if cfg!(target_os = "macos") { "m" } else { "l" };
        assert_eq!((name.as_str(), plugin.unwrap().command), ("my-plugin", vec![own.to_string()]));
        // Some editors put a mark at the start.
        assert!(read("\u{feff}{\"command\": [\"a\"]}").1.is_ok());
        for bad in ["", "[]", "{}", r#"{"command": "a b"}"#, r#"{"command": []}"#, r#"{"command": [""]}"#, r#"{"command": ["a", 1]}"#, r#"{"command": {"beos": ["a"]}}"#] {
            assert!(read(bad).1.is_err(), "{bad}");
        }
    }

    #[test]
    fn a_plugin_may_tell_about_itself() {
        let a = about(&json(br#"{"description": "Fans\nand heat", "author": "Dara", "version": "1.2", "website": "https://example.com/a?b=c"}"#).unwrap());
        assert_eq!((a.text.as_str(), a.author.as_str(), a.version.as_str()), ("Fans and heat", "Dara", "1.2"));
        assert_eq!(a.website.as_deref(), Some("https://example.com/a?b=c"));
        for bad in ["http://example.com", "file:///c:/windows/notepad.exe", "notepad.exe", "https://", "https://a b", "https://a\u{202e}b", " https://a", ""] {
            assert_eq!(about(&json!({"website": bad})).website, None, "{bad}");
        }
        for nothing in ["", "oops", "[]", r#"{"author": 3}"#] {
            assert_eq!(about(&json(nothing.as_bytes()).unwrap_or_default()), About::default(), "{nothing}");
        }
    }

    #[test]
    fn a_plugin_cannot_run_all_the_time() {
        for (given, every) in [("0", 5), ("7", 7), ("99999999999999", 86400), ("-3", 60), ("\"x\"", 60)] {
            let plugin = read(&format!(r#"{{"command": ["a"], "interval": {given}}}"#)).1.unwrap();
            assert_eq!(plugin.every, Duration::from_secs(every), "{given}");
        }
        let every = Duration::from_secs(60);
        assert_eq!(wait(every, 1), Duration::from_secs(120));
        assert_eq!(wait(every, 99), LATER);
        // One that is rare anyway does not come sooner for failing.
        assert_eq!(wait(LATER * 3, 5), LATER * 3);
    }

    #[test]
    fn the_whole_command_is_shown_or_it_cannot_be_agreed_to() {
        assert_eq!(shown(&["a b".into(), "c".into(), String::new()]), r#""a b" c """#);
        assert!(!shown(&["a\u{202e}b".into()]).contains('\u{202e}'));
        let long = format!(r#"{{"command": ["python", "{}"]}}"#, "x".repeat(80));
        assert_eq!(read(&long).1, Err("Its command is too long to show here"));
    }

    #[test]
    fn a_card_opens_only_addresses_of_the_web() {
        let good = card("n", r#"{"url": " https://a.com/b?c=1 ", "progress": 1.7, "actions": [{"id": "x", "url": "http://a.com"}]}"#).unwrap();
        assert_eq!((&good.url[..], &good.actions[0].url[..], good.progress), ("https://a.com/b?c=1", "http://a.com", 1.0));
        for odd in ["calc.exe", "file:///etc/passwd", "-x", "https://", "https://a b"] {
            let c = card("n", &json!({ "url": odd, "actions": [{ "id": "x", "url": odd }] }).to_string()).unwrap();
            assert!(c.url.is_empty() && c.actions[0].url.is_empty() && c.progress < 0.0, "{odd}");
        }
    }

    #[test]
    fn a_card_is_read_and_kept_small() {
        let c = card("Mine", r##"{"title": "PR #45", "text": "a\nb", "color": "#30d158", "icon": "check", "live": true,
            "lines": ["1", "", 2, "3", "4"], "actions": [{"id": "open", "label": "Open"}, {"label": "x"}, {"id": "b"}, {"id": "c"}, {"id": "d"}]}"##).unwrap();
        assert_eq!((c.title.as_str(), c.text.as_str(), c.bar.as_str()), ("PR #45", "a b", "PR #45"));
        assert_eq!((c.tint, c.live, c.hidden), (Some([0x30, 0xd1, 0x58]), true, false));
        assert_eq!(c.lines, ["1", "3"]);
        assert_eq!(c.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Open", "b", "c"]);
        let c = card("Mine", &json!({"title": "x".repeat(9999), "text": "a\u{202e}b"}).to_string()).unwrap();
        assert_eq!((c.title.chars().count(), c.text.as_str()), (121, "a\u{25a1}b"));
        assert_eq!(card("Mine", "{}").unwrap().title, "Mine");
        for junk in ["", "hello", "[]", "3", "{", "null"] {
            assert_eq!(card("Mine", junk), None, "{junk}");
        }
    }

    #[test]
    fn a_bad_colour_is_only_left_out() {
        for bad in ["a\u{e9}abc", "\u{e9}\u{e9}\u{e9}", "#12345", "red", "", "#1234567"] {
            assert_eq!(card("Mine", &json!({"color": bad}).to_string()).unwrap().tint, None, "{bad}");
        }
    }

    #[test]
    fn nothing_is_on_until_agreed_and_a_new_command_asks_again() {
        let dir = temp("agree");
        let file = dir.join("plugins.json");
        let (old, new) = (vec!["python".to_string(), "a.py".into()], vec!["python".to_string(), "b.py".into()]);
        assert!(agreed(&file).is_empty());
        flip(&file, "mine", old.clone()).unwrap();
        assert_eq!(agreed(&file).get("mine"), Some(&old));
        assert_ne!(agreed(&file).get("mine"), Some(&new));
        flip(&file, "mine", old).unwrap();
        assert!(agreed(&file).is_empty());
        // A broken file agrees to nothing.
        fs::write(&file, "{\"mine\": \"python a.py\"").unwrap();
        assert!(agreed(&file).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_folders_with_a_manifest() {
        let dir = temp("find");
        for (id, text) in [("b", "{\"command\": [\"x\"]}"), ("a", "oops"), (".git", "{\"command\": [\"x\"]}")] {
            fs::create_dir_all(dir.join(id)).unwrap();
            fs::write(dir.join(id).join("plugin.json"), text).unwrap();
        }
        fs::create_dir_all(dir.join("empty")).unwrap();
        fs::write(dir.join("file"), "x").unwrap();
        let found: Vec<_> = find(&dir).into_iter().map(|p| (p.id, p.plugin.is_ok())).collect();
        assert_eq!(found, [("a".to_string(), false), ("b".to_string(), true)]);
        assert!(find(&dir.join("nowhere")).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn runs_a_program_and_says_what_went_wrong() {
        let dir = temp("run");
        let go = |p: &Plugin, limit| run(p, None, &Stop::default(), limit);
        let p = prints(&dir, "p");
        fs::write(dir.join("card.json"), "{\"title\": \"Hi\"}").unwrap();
        assert_eq!(go(&p, SOON).unwrap().unwrap().title, "Hi");
        fs::write(dir.join("card.json"), "hello").unwrap();
        assert_eq!(go(&p, SOON), Err(Trouble::Junk));
        fs::write(dir.join("card.json"), "x".repeat(MUCH * 4)).unwrap();
        assert_eq!(go(&p, SOON), Err(Trouble::Much));
        // A button may do its work without a word.
        fs::write(dir.join("card.json"), "").unwrap();
        assert_eq!(run(&p, Some("open"), &Stop::default(), SOON), Ok(None));
        assert_eq!(go(&p, SOON), Err(Trouble::Junk));
        fs::remove_file(dir.join("card.json")).unwrap();
        assert!(matches!(go(&p, SOON), Err(Trouble::Code(Some(_)))));
        let missing = Plugin { command: vec!["no-such-program-here".into()], ..p.clone() };
        assert!(matches!(go(&missing, SOON), Err(Trouble::Start(_))));
        let start = Instant::now();
        assert_eq!(go(&hangs(&dir, "h"), Duration::from_millis(300)), Err(Trouble::Slow));
        assert!(start.elapsed() < Duration::from_secs(5));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_button_is_told_to_the_program() {
        let dir = temp("button");
        let command = command(&["cmd", "/C", "echo %SKYLIGHT_ACTION%"], &["sh", "-c", "echo $SKYLIGHT_ACTION"]);
        let p = Plugin { command, ..prints(&dir, "p") };
        let said = output(&p, Some("open"), &Stop::default(), SOON).unwrap();
        assert_eq!(String::from_utf8_lossy(&said).trim(), "open");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_stuck_one_holds_up_no_other() {
        let dir = temp("stuck");
        fs::write(dir.join("card.json"), "{\"title\": \"Hi\"}").unwrap();
        let (host, news) = host(Duration::from_secs(3));
        host.sync(vec![hangs(&dir, "stuck"), prints(&dir, "fine")]);
        let first = news.recv_timeout(SOON).unwrap();
        assert_eq!(first.id, "fine");
        assert!(matches!(first.what, What::Card(c) if c.title == "Hi"));
        let second = news.recv_timeout(SOON).unwrap();
        assert_eq!((second.id.as_str(), second.what), ("stuck", What::Failed));
        host.stop();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_that_is_switched_off_ends_at_once_and_says_no_more() {
        let dir = temp("off");
        let (host, news) = host(SOON);
        host.sync(vec![hangs(&dir, "h")]);
        let start = Instant::now();
        let stop = loop {
            if let Some(stop) = host.lock().all[0].stop.clone().filter(|s| s.lock().1.is_some()) {
                break stop;
            }
            assert!(start.elapsed() < SOON);
            thread::sleep(Duration::from_millis(5));
        };
        host.sync(vec![]);
        assert!(stop.lock().0);
        // Its thread lets go of this once the program has ended.
        while Arc::strong_count(&stop) > 1 {
            assert!(start.elapsed() < SOON);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(news.try_recv().is_err());
        assert!(!host.lock().awake);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_click_runs_it_again_and_then_looks_what_changed() {
        let dir = temp("click");
        fs::write(dir.join("card.json"), "{\"title\": \"Hi\"}").unwrap();
        let (host, news) = host(SOON);
        host.sync(vec![prints(&dir, "p")]);
        news.recv_timeout(SOON).unwrap();
        host.click("nobody", "x");
        assert!(news.recv_timeout(Duration::from_millis(400)).is_err());
        host.click("p", "x");
        assert!(matches!(news.recv_timeout(SOON).unwrap().what, What::Card(_)));
        host.stop();
        // Nothing starts once the island quits.
        host.sync(vec![prints(&dir, "p")]);
        assert!(host.lock().all.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failing_one_keeps_its_card_for_a_while() {
        let (host, news) = host(SOON);
        // Never due, so only the calls below count.
        host.lock().all.push(Job {
            plugin: prints(Path::new("."), "p"), stamp: 1, next: Instant::now(), stop: None, action: None, again: false, options: BTreeMap::new(), fails: 0, trouble: None,
        });
        for what in [What::Failed, What::Failed, What::Nothing] {
            host.ran(1, Err(Trouble::Slow));
            assert_eq!(news.try_recv().unwrap().what, what);
        }
        host.ran(1, Ok(card("p", "{\"hidden\": true}")));
        assert_eq!(news.try_recv().unwrap().what, What::Nothing);
        let state = host.lock().all.first().map(|j| (j.fails, j.trouble.clone()));
        assert_eq!(state, Some((0, None)));
        // From before it was switched off and on.
        host.ran(7, Ok(card("p", "{}")));
        assert!(news.try_recv().is_err());
    }
}
