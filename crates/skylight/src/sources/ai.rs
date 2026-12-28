//! AI coding tools: how much of each limit is used, and what they are doing.
//! Most report through hooks and a named pipe, and one through a plugin
//! that does the same. Another keeps a local log that is read from the end,
//! and uses the hooks only for its questions. No account tokens are touched.

use super::apps::{exe, stem};
use super::{post, Event};
use serde_json::{json, Value};
use skylight_hook::step as kinds;
use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, OnceLock};
use std::thread::Thread;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg_attr(windows, path = "../windows/sources/ai.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/ai.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/ai.rs")]
mod sys;
use sys::{called, listen, running, Line, HOME};

/// Home folders of the tools. Labels on screen come from these.
pub const HOOKED: &str = ".claude";
pub const LOGGED: &str = ".codex";
pub const AGENT: &str = ".gemini/antigravity";
/// The one that takes a plugin. It keeps its folder here on every system.
pub const PLUGGED: &str = ".config/opencode";
pub const CURSOR: &str = ".cursor";
pub const GROK: &str = ".grok";
pub const TOOLS: [&str; 6] = [HOOKED, LOGGED, AGENT, PLUGGED, CURSOR, GROK];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limit {
    /// 0 to 1.
    pub used: f32,
    /// Unix seconds.
    pub resets: i64,
}

impl Limit {
    /// Past its reset time the old figure no longer holds.
    pub fn now(self, now: i64) -> f32 {
        if self.resets > now { self.used } else { 0.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    pub short: Option<Limit>,
    pub week: Option<Limit>,
    /// When this was read, Unix seconds.
    pub at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Working,
    Waiting,
    Done,
    /// Open, with nothing running.
    Idle,
    Gone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub session: String,
    pub phase: Phase,
    pub folder: String,
    /// The tool and the processes above it, one of which owns its window.
    pub pids: Vec<u32>,
    /// The tool itself, to notice when it closes.
    pub owner: Option<u32>,
    /// Final reply of the last turn. Kept in memory only.
    pub reply: Option<String>,
    /// The tool call this is about.
    pub mark: Option<String>,
    /// The user just sent a prompt, which begins a turn.
    pub prompt: bool,
}

/// What a tool is doing right now. Kept in memory only, and of a file only its
/// name is known here.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Edit(Option<String>),
    Read(Option<String>),
    Test,
    Command,
    Search,
    Web,
    Page,
    Helper,
}

impl Step {
    fn new(kind: &str, file: Option<String>) -> Option<Self> {
        let file = file.map(|f| one_line(&f)).filter(|f| !f.is_empty());
        Some(match kind {
            kinds::EDIT => Self::Edit(file),
            kinds::READ => Self::Read(file),
            kinds::TEST => Self::Test,
            kinds::COMMAND => Self::Command,
            kinds::SEARCH => Self::Search,
            kinds::WEB => Self::Web,
            kinds::PAGE => Self::Page,
            kinds::HELPER => Self::Helper,
            _ => return None,
        })
    }

    /// Forgets which file it is.
    pub fn hide_file(&mut self) {
        if let Self::Edit(file) | Self::Read(file) = self {
            *file = None;
        }
    }
}

/// A name that is safe to put in a line of text.
pub fn one_line(name: &str) -> String {
    visible(&name.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Something a tool wants to know. Dropping it leaves the decision to the
/// tool's own prompt.
pub struct Ask {
    pub from: usize,
    pub session: String,
    pub folder: String,
    pub pids: Vec<u32>,
    pub want: Want,
    pub mark: Option<String>,
    line: Line,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// To use a tool, or to start on a plan. `whole` is false when `detail` is
    /// only the beginning, and `shell` is true when it is a command.
    Leave { tool: String, detail: String, whole: bool, plan: bool, shell: bool },
    Choice(Vec<Question>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub text: String,
    pub header: String,
    /// Label and explanation.
    pub options: Vec<(String, String)>,
    pub many: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub picks: Vec<usize>,
    pub text: String,
}

/// A finished session that waits a while for what the user writes back.
pub struct Desk {
    pub from: usize,
    pub session: String,
    pub pids: Vec<u32>,
    line: Line,
}

impl Desk {
    pub fn send(self, text: &str) {
        self.line.say(text.into());
    }

    pub fn waiting(&self) -> bool {
        self.line.waiting()
    }
}

impl Ask {
    /// One that nobody waits for.
    #[cfg(test)]
    pub fn sample(want: Want) -> Self {
        Self { from: 0, session: "s".into(), folder: "site".into(), pids: vec![], want, mark: None, line: Line::nobody() }
    }

    pub fn answer(self, allow: bool) {
        self.line.say(if allow { "allow" } else { "deny" }.into());
    }

    pub fn choose(self, answers: &[Answer]) {
        let all: Vec<Value> = answers.iter().map(|a| json!({ "picks": a.picks, "text": a.text })).collect();
        self.line.say(Value::Array(all).to_string());
    }

    pub fn waiting(&self) -> bool {
        self.line.waiting()
    }
}

/// The program of the tool that keeps logs, among the processes of a session.
/// It takes messages for its sessions.
pub fn program(pids: &[u32]) -> Option<String> {
    pids.iter().filter_map(|p| exe(*p)).find(|path| {
        // Its desktop app has the same name, but only opens a window.
        stem(path) == LOGGED.trim_start_matches('.')
            && !Path::new(path).parent().is_some_and(|dir| dir.join("resources").is_dir())
            // On a Mac that app is a bundle.
            && !(cfg!(target_os = "macos") && path.contains(".app/Contents/MacOS/"))
    })
}

/// Leaves a message for a session of that tool, and tells how it went.
pub fn queue(program: String, session: String, text: String) {
    std::thread::spawn(move || {
        let mut command = std::process::Command::new(program);
        sys::quiet(&mut command);
        let done = command
            .args(["queue", "--thread", &session, "--resume", &format!("--message={text}")])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if !done.is_ok_and(|s| s.success()) {
            post(Event::Unsent(session, text));
        }
    });
}

#[derive(Debug, PartialEq)]
pub enum Update {
    Limits(Limits),
    Activity(Activity),
    /// What a session is doing now.
    Step(String, Step),
}

/// Name of a tool, from its home folder.
pub fn name(tool: &str) -> String {
    let last = tool.rsplit('/').next().unwrap_or(tool);
    // It writes its name with a capital in the middle.
    if tool == PLUGGED {
        return "OpenCode".into();
    }
    let mut letters = last.trim_start_matches('.').chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

pub fn home() -> PathBuf {
    std::env::var_os(HOME).unwrap_or_default().into()
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Last limits from the hooked tool, kept so a restart still has them.
fn store() -> PathBuf {
    crate::config::Config::path().with_file_name("usage.json")
}

fn restore() -> Option<Update> {
    let at = fs::metadata(store()).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    message(&serde_json::from_slice(&fs::read(store()).ok()?).ok()?, at.as_secs() as i64)
}

/// Whether to read the logs of the second tool, and the thread that does.
static FOLLOW: AtomicBool = AtomicBool::new(true);
static READER: OnceLock<Thread> = OnceLock::new();

pub fn follow(on: bool) {
    FOLLOW.store(on, Relaxed);
    if let Some(reader) = READER.get() {
        reader.unpark();
    }
}

/// Shows the hooked tool's last known limits until it reports new ones.
pub fn recall() {
    if let Some(update) = restore().filter(|_| crate::connect::connected(0)) {
        post(Event::Ai(0, update));
    }
}

pub fn start() {
    recall();
    if let Some(folder) = store().parent() {
        let _ = fs::create_dir_all(folder);
    }
    super::work("ai pipe", listen);
    let logs = home().join(LOGGED).join("sessions");
    if logs.is_dir() {
        let _ = READER.set(super::work("ai logs", move || watch(&logs)).thread().clone());
    }
}

/// Takes in one message of the hook program. `line` still leads back to it.
fn hear(text: Vec<u8>, line: Line, saved: &mut Vec<u8>) {
    let Ok(v) = serde_json::from_slice::<Value>(&text) else { return };
    if v["kind"] == "run" {
        if let Some(mut run) = super::run::parse(&v) {
            run.pids = lineage(run.pids, "").0;
            post(Event::Run(run));
        }
        return;
    }
    if v["kind"] == "alert" {
        // Only for a plugin the user switched on. Without an answer the app
        // shows it by itself.
        if let Some(alert) = super::alert::parse(&v).filter(|a| super::plugins::runs(&a.from)) {
            line.say("shown".into());
            post(Event::Alert(alert));
        }
        return;
    }
    let Some(update) = message(&v, now()) else { return };
    if matches!(update, Update::Limits(_)) && text != *saved {
        let _ = fs::write(store(), &text);
        saved.clone_from(&text);
    }
    let from = v["from"].as_u64().map_or(0, |f| f as usize);
    if from >= TOOLS.len() {
        return;
    }
    let more = match v["kind"].as_str() {
        Some("ask") => question(&v, from, &update, line).map(|ask| Event::Ask(Box::new(ask))),
        Some("reply") => desk(from, &update, line).map(Event::Desk),
        _ => None,
    };
    post(Event::Ai(from, update));
    if let Some(more) = more {
        post(more);
    }
}

fn desk(from: usize, update: &Update, line: Line) -> Option<Desk> {
    let Update::Activity(a) = update else { return None };
    Some(Desk { from, session: a.session.clone(), pids: a.pids.clone(), line })
}

fn question(v: &Value, from: usize, update: &Update, line: Line) -> Option<Ask> {
    let Update::Activity(a) = update else { return None };
    Some(Ask {
        from,
        session: a.session.clone(),
        folder: a.folder.clone(),
        pids: a.pids.clone(),
        want: want(v)?,
        mark: a.mark.clone(),
        line,
    })
}

fn want(v: &Value) -> Option<Want> {
    let text = |v: &Value| v.as_str().map(visible);
    let Some(all) = v["questions"].as_array() else {
        return Some(Want::Leave {
            tool: text(&v["tool"])?, detail: text(&v["detail"])?, whole: v["whole"] == true, plan: v["plan"] == true,
            shell: v["shell"] == true,
        });
    };
    let all: Option<Vec<Question>> = all.iter().map(|q| {
        let options: Option<Vec<_>> = q["options"].as_array()?.iter().map(|o| Some((text(&o[0])?, text(&o[1])?))).collect();
        Some(Question { text: text(&q["text"])?, header: text(&q["header"])?, options: options?, many: q["many"] == true })
    }).collect();
    // More options than fit on the island are for the tool's own prompt.
    all.filter(|a| !a.is_empty() && a.iter().all(|q| q.options.len() <= 6)).map(Want::Choice)
}

/// Shows characters that could hide or reorder text as a plain mark.
pub(super) fn visible(text: &str) -> String {
    let hides = |c: char| {
        (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
    };
    text.chars().map(|c| if hides(c) { '\u{25a1}' } else { c }).collect()
}

fn message(v: &Value, now: i64) -> Option<Update> {
    if v["kind"] == "limits" {
        let get = |name: &str| {
            Some(Limit {
                used: v[name]["used"].as_f64()? as f32 / 100.0,
                resets: v[name]["resets"].as_f64()? as i64,
            })
        };
        let limits = Limits { short: get("short"), week: get("week"), at: now };
        return (limits.short.is_some() || limits.week.is_some()).then_some(Update::Limits(limits));
    }
    if v["kind"] == "step" {
        let step = Step::new(v["step"].as_str()?, v["file"].as_str().map(Into::into))?;
        return Some(Update::Step(v["session"].as_str()?.into(), step));
    }
    let pids = v["pids"].as_array()?.iter().filter_map(|p| Some(p.as_u64()? as u32)).collect();
    let (pids, owner) = lineage(pids, TOOLS[v["from"].as_u64().map_or(0, |f| f as usize).min(TOOLS.len() - 1)]);
    Some(Update::Activity(Activity {
        session: v["session"].as_str()?.into(),
        phase: match v["phase"].as_str()? {
            "working" => Phase::Working,
            "waiting" => Phase::Waiting,
            "done" => Phase::Done,
            "idle" => Phase::Idle,
            _ => Phase::Gone,
        },
        folder: v["folder"].as_str().unwrap_or("").into(),
        pids, owner,
        reply: v["reply"].as_str().map(plain).filter(|r| !r.is_empty()),
        mark: v["mark"].as_str().map(Into::into),
        prompt: v["prompt"] == true,
    }))
}

/// Leaves the desktop, which is above everything, out of a chain of processes
/// and finds the one that is the tool from the home folder `tool`.
fn lineage(mut pids: Vec<u32>, tool: &str) -> (Vec<u32>, Option<u32>) {
    let name = |p: &u32| called(*p).map(|e| stem(&e)).unwrap_or_default();
    pids.retain(|p| !["explorer", "systemd", "gnome-shell", "plasmashell", "kwin_wayland"].contains(&name(p).as_str()));
    let tool = tool.rsplit('/').next().unwrap_or(tool).trim_start_matches('.');
    // One comes in several editions, whose names begin the same.
    let owner = pids.iter().copied().find(|p| {
        let name = name(p);
        name == "node" || !tool.is_empty() && (name == tool || name.strip_prefix(tool).is_some_and(|rest| rest.starts_with(' ')))
    });
    (pids, owner)
}

/// Reply text without the marks meant for a markdown viewer.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let body = line.trim_start();
        if body.starts_with("```") {
            continue;
        }
        let indent = &line[..line.len() - body.len()];
        let body = body.trim_start_matches('#').trim_start_matches("> ");
        let body = body.strip_prefix("- ").or(body.strip_prefix("* ")).map_or(body.trim_start().into(), |b| format!("\u{2022} {b}"));
        out += indent;
        out += &links(&body.replace("**", "").replace('`', ""));
        out.push('\n');
    }
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out.trim().into()
}

/// `[name](address)` becomes `name`.
fn links(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, name, after)) = (|| {
        let (before, tail) = rest.split_once('[')?;
        let (name, tail) = tail.split_once("](")?;
        let (_, after) = tail.split_once(')')?;
        Some((before, name, after))
    })() {
        out += before;
        out += name;
        rest = after;
    }
    out + rest
}

const LOOK: Duration = Duration::from_secs(8);
const LOOK_BUSY: Duration = Duration::from_secs(2);
/// What writes a log is taken to be the same process for this long, while that one runs.
const SAME: Duration = Duration::from_secs(30);
const TAIL: u64 = 192 * 1024;
/// Enough of a log's end to find when it was last written to.
const PEEK: u64 = 16 * 1024;
/// A log untouched for this long belongs to a session that is not running.
const STALE: i64 = 600;
/// A turn that began longer ago than this is not a new one.
const FRESH: i64 = 30;
/// Every look goes through this many of the newest days.
const DAYS: usize = 3;
/// Seconds between looks at older days, for chats that are taken up again.
const SWEEP: i64 = 60;
/// Those left alone for longer than this are not looked at.
const FORGOTTEN: i64 = 30 * 86_400;

fn watch(root: &Path) {
    let mut watcher = Watcher::default();
    // What wrote the last log, as going through all processes takes a while.
    let mut known: Option<(Instant, PathBuf, Vec<u32>, u32)> = None;
    loop {
        if !FOLLOW.load(Relaxed) {
            // Begin afresh once it is wanted again.
            watcher = Watcher::default();
            std::thread::park();
            continue;
        }
        for (path, found) in watcher.look(root, now()) {
            if let Some(limits) = found.limits {
                post(Event::Ai(1, Update::Limits(limits)));
            }
            let Some(phase) = found.phase else { continue };
            known = known.filter(|(at, log, _, owner)| at.elapsed() < SAME && *log == path && exe(*owner).is_some());
            let (pids, owner) = match &known {
                Some((_, _, pids, owner)) => (pids.clone(), Some(*owner)),
                None => lineage(running(LOGGED.trim_start_matches('.')), LOGGED),
            };
            if let (None, Some(owner)) = (&known, owner) {
                known = Some((Instant::now(), path.clone(), pids.clone(), owner));
            }
            post(Event::Ai(1, Update::Activity(Activity {
                session: thread(&path),
                phase,
                folder: folder(&path).unwrap_or_default(),
                pids, owner,
                reply: found.reply,
                mark: None,
                prompt: found.begins,
            })));
            if let Some((_, step)) = found.step.filter(|_| phase == Phase::Working) {
                post(Event::Ai(1, Update::Step(thread(&path), step)));
            }
        }
        std::thread::park_timeout(if watcher.busy() { LOOK_BUSY } else { LOOK });
    }
}

/// Path, size and time of a log.
type Log = (PathBuf, u64, i64);

#[derive(Default)]
struct Watcher {
    /// Size of every log at the last look.
    seen: HashMap<PathBuf, u64>,
    /// Last known phase of the sessions that did something.
    phases: HashMap<PathBuf, Phase>,
    /// When the last turn of each began, and the call it was last seen at.
    turns: HashMap<PathBuf, i64>,
    calls: HashMap<PathBuf, String>,
    /// Logs from older days that are in use.
    older: Vec<PathBuf>,
    /// When the older days were last looked at.
    swept: Option<i64>,
}

impl Watcher {
    fn busy(&self) -> bool {
        self.phases.values().any(|p| *p == Phase::Working)
    }

    /// What is new in the logs since the last look, oldest first.
    fn look(&mut self, root: &Path, now: i64) -> Vec<(PathBuf, Found)> {
        let first = self.swept.is_none();
        let mut logs = self.logs(root, now);
        logs.sort_by_key(|l| l.2);
        let newest = logs.last().map(|l| l.0.clone());
        let mut news = vec![];
        for (path, size, at) in logs {
            let before = self.seen.insert(path.clone(), size);
            if before == Some(size) {
                continue;
            }
            // Old logs matter only for the last known limits.
            if first && now - at >= STALE && newest.as_ref() != Some(&path) {
                continue;
            }
            let Ok(text) = tail(&path, size, TAIL) else { continue };
            let mut found = scan(&text, at.max(written(&text).unwrap_or(at)));
            if now - found.at >= STALE {
                found.phase = None;
            } else if found.phase.is_none() {
                // The turn began before this piece of the log.
                let known = self.phases.get(&path).filter(|_| before.is_some_and(|b| b <= size && size - b <= TAIL));
                match known {
                    Some(phase) => found.phase = Some(*phase).filter(|p| *p == Phase::Working),
                    None => (found.phase, found.reply, found.turn) = further(&path, size),
                }
            }
            if let Some(phase) = found.phase {
                self.phases.insert(path.clone(), phase);
            }
            if let Some(turn) = found.turn.filter(|_| found.phase == Some(Phase::Working)) {
                let new = self.turns.insert(path.clone(), turn) != Some(turn);
                // One that has gone on for a while was there before we were.
                found.begins = new && now - turn < FRESH;
            }
            // Each step is told once, however often the log grows meanwhile.
            found.step = found.step.filter(|(call, _)| self.calls.insert(path.clone(), call.clone()).as_ref() != Some(call));
            // What finished before we started, or long ago, is not news.
            if found.phase == Some(Phase::Done) && (first || found.turn.is_some_and(|t| now - t >= STALE)) {
                found.phase = Some(Phase::Idle);
            }
            news.push((path, found));
        }
        news
    }

    /// The logs worth a look. A session keeps writing where it began, so one
    /// from an older day can be in use too.
    fn logs(&mut self, root: &Path, now: i64) -> Vec<Log> {
        // Folders are year/month/day.
        let mut days: Vec<_> = inside(root).iter().flat_map(|y| inside(y)).flat_map(|m| inside(&m)).collect();
        let late = days.split_off(days.len().saturating_sub(DAYS));
        let mut logs: Vec<Log> = late.iter().flat_map(|d| inside(d)).filter_map(measure).collect();
        let first = self.swept.is_none();
        if first {
            for (path, size, at) in logs.iter_mut().filter(|l| now - l.2 >= STALE) {
                // The system can be late to note the time of a file in use.
                let said = tail(path, *size, PEEK).ok().and_then(|t| written(&t));
                *at = said.map_or(*at, |t| t.max(*at));
            }
        }
        if self.swept.is_some_and(|s| (now - s).abs() < SWEEP) {
            logs.extend(self.older.iter().cloned().filter_map(measure));
            return logs;
        }
        self.swept = Some(now);
        let old: Vec<Log> = days.iter().flat_map(|d| older(d, now)).filter_map(measure).collect();
        let used = |l: &&Log| now - l.2 < STALE || (!first && self.seen.get(&l.0) != Some(&l.1));
        self.older = old.iter().filter(used).map(|l| l.0.clone()).collect();
        logs.extend(old);
        logs
    }
}

fn seconds(m: &fs::Metadata) -> Option<i64> {
    Some(m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

/// What a folder holds, in order.
fn inside(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    all
}

/// What a folder of an older day holds, without what is long forgotten.
fn older(dir: &Path, now: i64) -> Vec<PathBuf> {
    let kept = |e: &fs::DirEntry| e.metadata().ok().and_then(|m| seconds(&m)).is_some_and(|at| now - at < FORGOTTEN);
    fs::read_dir(dir).into_iter().flatten().flatten().filter(kept).map(|e| e.path()).collect()
}

/// Asks the file itself. What Windows lists for a folder stays as it was for as
/// long as the tool keeps the file open. Chats that rest are packed into files
/// of another kind, which are left out.
fn measure(path: PathBuf) -> Option<Log> {
    path.extension().filter(|e| *e == "jsonl")?;
    let m = fs::metadata(&path).ok()?;
    Some((path, m.len(), seconds(&m)?))
}

/// The end of a log, at most `most` bytes.
fn tail(path: &Path, size: u64, most: u64) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(size.saturating_sub(most)))?;
    let mut bytes = vec![];
    file.take(most).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Phase, reply and time of the last turn when it began before the usual tail.
fn further(path: &Path, size: u64) -> (Option<Phase>, Option<String>, Option<i64>) {
    for most in [TAIL * 4, TAIL * 16, TAIL * 64] {
        let Ok(text) = tail(path, size, most) else { return (None, None, None) };
        let found = scan(&text, 0);
        if found.phase.is_some() || size <= most {
            return (found.phase, found.reply, found.turn);
        }
    }
    // Nothing ended in all of that, so it still goes on.
    (Some(Phase::Working), None, None)
}

/// When the last event in a piece of log was written.
fn written(text: &str) -> Option<i64> {
    text.lines().rev().find_map(|l| unix(l.strip_prefix("{\"timestamp\":\"")?))
}

/// Unix seconds of a time such as `2026-12-20T16:18:30.360Z`.
fn unix(time: &str) -> Option<i64> {
    let part = |from: usize, to: usize| time.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    let (hour, minute, second) = (part(11, 13)?, part(14, 16)?, part(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Years that begin in March have their leap day at the end.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

#[derive(Default, Debug, PartialEq)]
struct Found {
    /// When the log was last written to.
    at: i64,
    limits: Option<Limits>,
    phase: Option<Phase>,
    /// When that phase began.
    turn: Option<i64>,
    reply: Option<String>,
    /// That turn was not there at the last look.
    begins: bool,
    /// The last tool call of a turn that still goes on, and its id.
    step: Option<(String, Step)>,
}

/// The step in a line that calls a tool, and the id of the call.
fn call(p: &Value) -> Option<(String, Step)> {
    let id = p["call_id"].as_str().or(p["id"].as_str())?.to_string();
    let step = match p["type"].as_str()? {
        "web_search_call" => Step::Web,
        "local_shell_call" => shell(&p["action"]["command"])?,
        // What it is given is either text or an object written as text.
        kind => {
            let given = p[if kind == "function_call" { "arguments" } else { "input" }].as_str()?;
            let input: Value = serde_json::from_str(given).unwrap_or_default();
            match p["name"].as_str()? {
                "apply_patch" => patch(input["input"].as_str().unwrap_or(given)),
                "shell" | "shell_command" | "exec_command" | "container.exec" => {
                    shell(["command", "cmd"].iter().map(|k| &input[*k]).find(|v| !v.is_null())?)?
                }
                "exec" => script(given)?,
                _ => return None,
            }
        }
    };
    Some((id, step))
}

/// A command, as one line or as a list of words. Patches come this way too.
fn shell(command: &Value) -> Option<Step> {
    let line = match command {
        Value::Array(words) => {
            let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
            // `bash -lc "..."` is about what is in the quotes.
            match words[..] {
                [_, flag, line] if flag.starts_with('-') && flag.ends_with('c') || flag.eq_ignore_ascii_case("-command") => line.to_string(),
                _ => words.join(" "),
            }
        }
        line => line.as_str()?.to_string(),
    };
    if line.contains(PATCH) {
        return Some(patch(&line));
    }
    Step::new(kinds::command(&line), None)
}

const PATCH: &str = "*** Begin Patch";

/// The first file a patch is about.
fn patch(text: &str) -> Step {
    let file = text.lines().find_map(|l| ["Update", "Add", "Delete"].iter().find_map(|w| l.trim().strip_prefix(&format!("*** {w} File: "))));
    Step::Edit(file.and_then(kinds::name).map(|f| one_line(&f)))
}

/// Newer versions write a small script that calls the tools. The last call in
/// it that says anything is what it is about.
fn script(text: &str) -> Option<Step> {
    let calls: Vec<(usize, &str)> = text.match_indices("tools.").map(|(at, dot)| (at, &text[at + dot.len()..])).collect();
    calls.iter().rev().find_map(|(_, rest)| {
        let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_')?;
        let (name, given) = rest.split_at(end);
        match name {
            "apply_patch" => Some(match written_in(text, PATCH) {
                Some(text) => patch(&text),
                None => Step::Edit(None),
            }),
            "exec_command" | "shell" | "shell_command" => {
                let from = ["cmd", "command"].iter().find_map(|k| {
                    let after = given.split_once(k)?.1.trim_start_matches(['"', '\'']).trim_start();
                    after.strip_prefix(':').map(str::trim_start)
                });
                Step::new(from.and_then(quoted).map_or(kinds::COMMAND, |line| kinds::command(&line)), None)
            }
            "web__run" | "web_search" => Some(Step::Web),
            _ => None,
        }
    })
}

/// The text from `mark` on, with the line ends that are written as `\n`.
fn written_in(text: &str, mark: &str) -> Option<String> {
    Some(text[text.find(mark)?..].replace("\\r", "").replace("\\n", "\n"))
}

/// What is in the quotes that `text` begins with.
fn quoted(text: &str) -> Option<String> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let (mut out, mut escaped) = (String::new(), false);
    for c in text.chars().skip(1) {
        match (escaped, c) {
            (true, 'n') => out.push('\n'),
            (true, c) => out.push(c),
            (false, '\\') => {}
            (false, c) if c == quote => return Some(out),
            (false, c) => out.push(c),
        }
        escaped = !escaped && c == '\\';
    }
    // The end was cut off.
    Some(out)
}

/// Latest limits, phase, reply and step in a piece of log. Unknown lines are
/// skipped.
fn scan(text: &str, at: i64) -> Found {
    let (mut limits, mut phase, mut turn, mut reply, mut step) = (None, None, None, None, None);
    const CALLS: [&str; 4] = ["\"function_call\"", "\"custom_tool_call\"", "\"local_shell_call\"", "\"web_search_call\""];
    const TURNS: [&str; 3] = ["\"task_started\"", "\"task_complete\"", "\"turn_aborted\""];
    for line in text.lines().rev() {
        // Cheap test first: most lines are long and irrelevant.
        let wanted = (limits.is_none() && line.contains("\"rate_limits\""))
            || (phase.is_none() && TURNS.iter().any(|t| line.contains(t)))
            // Only what came after the turn began.
            || (phase.is_none() && step.is_none() && CALLS.iter().any(|t| line.contains(t)));
        if !wanted {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let p = &v["payload"];
        match p["type"].as_str() {
            Some("task_started") if phase.is_none() => phase = Some(Phase::Working),
            Some("turn_aborted") if phase.is_none() => phase = Some(Phase::Idle),
            Some("task_complete") if phase.is_none() => {
                phase = Some(Phase::Done);
                let text: Option<String> = p["last_agent_message"].as_str().map(|t| t.chars().take(8192).collect());
                reply = text.map(|t| plain(&t)).filter(|t| !t.is_empty());
            }
            Some("token_count") if limits.is_none() => {
                let mut found = Limits { at, ..Default::default() };
                for w in [&p["rate_limits"]["primary"], &p["rate_limits"]["secondary"]] {
                    let (Some(used), Some(resets)) = (w["used_percent"].as_f64(), w["resets_at"].as_i64()) else {
                        continue;
                    };
                    let limit = Some(Limit { used: used as f32 / 100.0, resets });
                    if w["window_minutes"].as_i64().unwrap_or(0) <= 1440 {
                        found.short = limit;
                    } else {
                        found.week = limit;
                    }
                }
                limits = (found.short.is_some() || found.week.is_some()).then_some(found);
            }
            Some("function_call" | "custom_tool_call" | "local_shell_call" | "web_search_call") if phase.is_none() && step.is_none() => {
                step = call(p);
            }
            _ => {}
        }
        if turn.is_none() && phase.is_some() {
            turn = v["timestamp"].as_str().and_then(unix);
        }
        if limits.is_some() && phase.is_some() {
            break;
        }
    }
    Found { at, limits, phase, turn, reply, begins: false, step }
}

/// The session's own id, which ends the name of its log.
fn thread(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let id = name.len().checked_sub(36).and_then(|from| name.get(from..));
    id.map_or_else(|| name.to_string(), Into::into)
}

/// Project folder name from the log's first line.
fn folder(path: &Path) -> Option<String> {
    let mut head = vec![];
    File::open(path).ok()?.take(8192).read_to_end(&mut head).ok()?;
    let head = String::from_utf8_lossy(&head);
    let cwd = head.split_once("\"cwd\":\"")?.1.split_once('"')?.0;
    cwd.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r#"cut off line "rate_limits"
{"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":10.0,"window_minutes":300,"resets_at":50},"secondary":null}}}
{"type":"event_msg","payload":{"type":"task_started"}}
{"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":95.0,"window_minutes":300,"resets_at":100},"secondary":{"used_percent":48.0,"window_minutes":10080,"resets_at":900}}}}
{"type":"response_item","payload":{"type":"message","text":"\"task_complete\""}}"#;

    #[test]
    fn log_gives_the_latest_limits_and_phase() {
        let Found { limits, phase, .. } = scan(LOG, 7);
        let limits = limits.unwrap();
        assert_eq!(limits.short, Some(Limit { used: 0.95, resets: 100 }));
        assert_eq!(limits.week, Some(Limit { used: 0.48, resets: 900 }));
        assert_eq!((limits.at, phase), (7, Some(Phase::Working)));
    }

    #[test]
    fn log_without_limits_is_fine() {
        assert_eq!(scan("", 0), Found::default());
        let empty = r#"{"payload":{"type":"token_count","rate_limits":null}}"#;
        assert_eq!(scan(empty, 0), Found::default());
    }

    #[test]
    fn log_gives_the_reply_of_a_finished_turn() {
        let done = r#"{"payload":{"type":"task_complete","last_agent_message":"**Done.** See [the file](a/b.rs)."}}"#;
        let found = scan(done, 0);
        assert_eq!((found.phase, found.reply.as_deref()), (Some(Phase::Done), Some("Done. See the file.")));
        let next = format!("{done}\n{}", r#"{"payload":{"type":"task_started"}}"#);
        assert_eq!(scan(&next, 0).reply, None);
    }

    #[test]
    fn replies_lose_their_markup() {
        let text = "## Result\n\n\n\n- one `x`\n  - two\n```rust\nlet a = [1](b);\n```\n> quote [open";
        assert_eq!(plain(text), "Result\n\n\u{2022} one x\n  \u{2022} two\nlet a = 1;\nquote [open");
    }

    #[test]
    fn hidden_characters_become_visible() {
        assert_eq!(visible("ls\t-a\n\u{202e}x\r\u{200b}\u{1b}[2K"), "ls\t-a\n\u{25a1}x\u{25a1}\u{25a1}\u{25a1}[2K");
    }

    #[test]
    fn limit_clears_after_its_reset() {
        let l = Limit { used: 0.9, resets: 100 };
        assert_eq!((l.now(99), l.now(100)), (0.9, 0.0));
    }

    #[test]
    fn pipe_messages_parse() {
        let v = serde_json::json!({ "kind": "limits", "short": { "used": 50, "resets": 9 }, "week": { "used": null, "resets": null } });
        let want = Limits { short: Some(Limit { used: 0.5, resets: 9 }), week: None, at: 3 };
        assert_eq!(message(&v, 3), Some(Update::Limits(want)));
        let none = serde_json::json!({ "kind": "limits", "short": {}, "week": {} });
        assert_eq!(message(&none, 3), None);
        let v = serde_json::json!({ "kind": "phase", "phase": "waiting", "session": "s", "folder": "site", "pids": [4, 5] });
        let Some(Update::Activity(a)) = message(&v, 0) else { panic!() };
        assert_eq!((a.phase, a.folder.as_str(), a.pids), (Phase::Waiting, "site", vec![4, 5]));
    }

    #[test]
    fn steps_parse() {
        let step = |v: Value| message(&v, 0);
        let told = |step| Some(Update::Step("s".into(), step));
        assert_eq!(step(json!({ "kind": "step", "session": "s", "step": "edit", "file": "a\n\u{202e}b.rs" })), told(Step::Edit(Some("a \u{25a1}b.rs".into()))));
        assert_eq!(step(json!({ "kind": "step", "session": "s", "step": "test", "file": null })), told(Step::Test));
        for odd in [json!({ "kind": "step", "session": "s", "step": "dance" }), json!({ "kind": "step", "step": "test" }), json!({ "kind": "step" })] {
            assert_eq!(step(odd), None);
        }
        let mut read = Step::Read(Some("a.rs".into()));
        read.hide_file();
        assert_eq!(read, Step::Read(None));
    }

    #[test]
    fn log_gives_the_step_of_a_turn_that_goes_on() {
        let line = |p: Value| json!({ "type": "response_item", "payload": p }).to_string();
        let start = line(json!({ "type": "task_started" }));
        let step = |p: Value| scan(&format!("{start}\n{}", line(p)), 0).step.map(|s| s.1);
        let function = |name: &str, given: Value| step(json!({ "type": "function_call", "call_id": "1", "name": name, "arguments": given.to_string() }));
        let custom = |name: &str, given: &str| step(json!({ "type": "custom_tool_call", "call_id": "1", "name": name, "input": given }));
        let edit = |name: &str| Some(Step::Edit(Some(name.into())));

        assert_eq!(function("shell", json!({ "command": ["bash", "-lc", "cd /secret && cargo test"] })), Some(Step::Test));
        assert_eq!(function("shell", json!({ "command": ["powershell.exe", "-Command", "ls"] })), Some(Step::Command));
        assert_eq!(function("exec_command", json!({ "cmd": "npm test" })), Some(Step::Test));
        assert_eq!(function("shell_command", json!({ "command": "ls" })), Some(Step::Command));
        assert_eq!(function("shell", json!({ "command": ["apply_patch", "*** Begin Patch\n*** Add File: /secret/new.rs\n+x"] })), edit("new.rs"));
        assert_eq!(custom("apply_patch", "*** Begin Patch\n*** Update File: secret/a.rs\n@@"), edit("a.rs"));
        assert_eq!(custom("exec", r#"const r = await tools.exec_command({ cmd: "echo \"x\"; pytest -q", workdir: "/secret" }); text(r)"#), Some(Step::Test));
        assert_eq!(custom("exec", "text((await tools.exec_command({\"cmd\":`ls`})).output)"), Some(Step::Command));
        assert_eq!(custom("exec", r#"await tools.apply_patch("*** Begin Patch\n*** Update File: secret/b.rs\n@@")"#), edit("b.rs"));
        assert_eq!(custom("exec", "await tools.apply_patch(p)"), Some(Step::Edit(None)));
        assert_eq!(custom("exec", "text(await tools.web__run({ query: 'x' }))"), Some(Step::Web));
        assert_eq!(step(json!({ "type": "local_shell_call", "call_id": "1", "action": { "command": ["ls"] } })), Some(Step::Command));
        assert_eq!(step(json!({ "type": "web_search_call", "id": "1" })), Some(Step::Web));
        // Calls that say nothing, and odd ones.
        assert_eq!((custom("exec", "text(ALL_TOOLS)"), function("wait", json!({})), function("shell", json!({}))), (None, None, None));
        // What came before the turn, or before it ended, is over.
        let old = line(json!({ "type": "web_search_call", "id": "1" }));
        assert_eq!(scan(&format!("{old}\n{start}"), 0).step, None);
        assert_eq!(scan(&format!("{start}\n{old}\n{}", line(json!({ "type": "task_complete" }))), 0).step, None);
    }

    #[test]
    fn a_turn_begins_once_and_each_step_is_told_once() {
        let logs = Logs::new("steps");
        let (_, mut file) = logs.open("20", "a.jsonl");
        write(&mut file, 0, "task_complete");
        date(&file, NOON);
        let mut watcher = Watcher::default();
        let mut look = |second: i64| {
            let all = watcher.look(&logs.0, NOON + second);
            all.into_iter().map(|(_, f)| (f.begins, f.step.map(|s| s.1))).collect::<Vec<_>>()
        };
        look(0);
        write(&mut file, 1, "task_started");
        assert_eq!(look(62), [(true, None)]);
        write(&mut file, 1, "token_count");
        assert_eq!(look(64), [(false, None)]);
        let search = "{\"timestamp\":\"2026-12-20T12:01:05.000Z\",\"payload\":{\"type\":\"web_search_call\",\"id\":\"w\"}}\n";
        std::io::Write::write_all(&mut file, search.as_bytes()).unwrap();
        assert_eq!(look(66), [(false, Some(Step::Web))]);
        write(&mut file, 1, "token_count");
        assert_eq!(look(68), [(false, None)]);
        // It was at work long before the island came.
        let mut late = Watcher::default();
        assert_eq!(late.look(&logs.0, NOON + 300).into_iter().map(|(_, f)| f.begins).collect::<Vec<_>>(), [false]);
    }

    #[test]
    fn logs_and_hooks_agree_on_the_session() {
        let id = "01a29f31-85e5-7871-a708-af07caa18139";
        assert_eq!(thread(Path::new(&format!("C:/x/rollout-2026-12-23T02-19-12-{id}.jsonl"))), id);
        assert_eq!(thread(Path::new("C:/x/odd.jsonl")), "odd");
    }

    #[test]
    fn questions_parse_and_hide_nothing() {
        let q = |n: usize| json!({ "questions": [{ "text": "Which\u{202e}?", "header": "Kind", "many": true, "options": vec![json!(["Red", "warm"]); n] }] });
        let Some(Want::Choice(all)) = want(&q(2)) else { panic!() };
        assert_eq!((all[0].text.as_str(), all[0].options.len(), all[0].many), ("Which\u{25a1}?", 2, true));
        assert_eq!(want(&q(7)), None);
        let leave = json!({ "tool": "Bash", "detail": "ls", "whole": true, "shell": true });
        assert_eq!(want(&leave), Some(Want::Leave { tool: "Bash".into(), detail: "ls".into(), whole: true, plan: false, shell: true }));
    }

    #[test]
    fn names_come_from_the_folders() {
        assert!(TOOLS.iter().all(|t| name(t).chars().all(char::is_alphabetic) && name(t).starts_with(char::is_uppercase)));
        assert_eq!(TOOLS.map(name), ["Claude", "Codex", "Antigravity", "OpenCode", "Cursor", "Grok"]);
    }

    #[test]
    fn times_in_the_log_parse() {
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("2024-02-29T12:00:00.5Z"), Some(1_709_208_000));
        assert_eq!(unix("2026-12-20T16:18:30.360Z"), Some(1_797_783_510));
        assert_eq!((unix("2026-13-01T00:00:00Z"), unix("soon")), (None, None));
        // A piece of log can begin in the middle of a line.
        let text = "04:05Z\"}\n{\"timestamp\":\"1970-01-01T00:01:00Z\"}\n{\"timest";
        assert_eq!(written(text), Some(60));
    }

    /// 2026-12-20T12:00:00Z.
    const NOON: i64 = 1_797_768_000;

    /// A folder of logs, gone afterwards.
    struct Logs(PathBuf);

    impl Drop for Logs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Logs {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("skylight-test-logs-{label}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        /// Opens a log for writing, as the tool does.
        fn open(&self, day: &str, name: &str) -> (PathBuf, File) {
            let dir = self.0.join("2026/12").join(day);
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name);
            let file = File::options().create(true).append(true).open(&path).unwrap();
            (path, file)
        }
    }

    /// Writes an event of `minute` past `NOON`.
    fn write(file: &mut File, minute: i64, kind: &str) {
        use std::io::Write;
        let line = format!("{{\"timestamp\":\"2026-12-20T12:{minute:02}:00.000Z\",\"payload\":{{\"type\":\"{kind}\"}}}}\n");
        file.write_all(line.as_bytes()).unwrap();
    }

    fn fill(file: &mut File, minute: i64, bytes: u64) {
        write(file, minute, &"x".repeat(bytes as usize));
    }

    fn date(file: &File, at: i64) {
        file.set_modified(UNIX_EPOCH + Duration::from_secs(at as u64)).unwrap();
    }

    fn phases(watcher: &mut Watcher, logs: &Logs, minute: i64) -> Vec<Option<Phase>> {
        watcher.look(&logs.0, NOON + minute * 60).into_iter().map(|(_, f)| f.phase).collect()
    }

    #[test]
    fn a_log_that_stays_open_is_followed() {
        let logs = Logs::new("open");
        let (_, mut file) = logs.open("20", "a.jsonl");
        write(&mut file, 0, "task_complete");
        date(&file, NOON);
        let mut watcher = Watcher::default();
        assert_eq!(phases(&mut watcher, &logs, 30), [None]);
        write(&mut file, 31, "task_started");
        assert_eq!(phases(&mut watcher, &logs, 31), [Some(Phase::Working)]);
        assert!(watcher.busy());
        assert_eq!(phases(&mut watcher, &logs, 31), []);
        write(&mut file, 32, "task_complete");
        assert_eq!(phases(&mut watcher, &logs, 32), [Some(Phase::Done)]);
        assert!(!watcher.busy());
    }

    #[test]
    fn events_count_when_the_file_time_lags() {
        let logs = Logs::new("lag");
        let (_, mut file) = logs.open("20", "a.jsonl");
        write(&mut file, 29, "task_started");
        date(&file, NOON - 3 * 3600);
        // At the start, and while running.
        let mut watcher = Watcher::default();
        assert_eq!(phases(&mut watcher, &logs, 30), [Some(Phase::Working)]);
        write(&mut file, 40, "task_complete");
        date(&file, NOON - 3 * 3600);
        assert_eq!(phases(&mut watcher, &logs, 40), [Some(Phase::Done)]);
    }

    #[test]
    fn sessions_that_stopped_long_ago_stay_away() {
        let logs = Logs::new("stale");
        for name in ["a.jsonl", "b.jsonl"] {
            let (_, mut file) = logs.open("20", name);
            write(&mut file, 0, "task_started");
            date(&file, NOON);
        }
        // The newest is read all the same, for its limits.
        assert_eq!(phases(&mut Watcher::default(), &logs, 30), [None]);
    }

    #[test]
    fn packed_logs_are_left_out() {
        let logs = Logs::new("packed");
        for day in ["01", "18", "19", "20"] {
            let (_, mut file) = logs.open(day, "a.jsonl.zst");
            write(&mut file, 0, "task_started");
            date(&file, NOON);
        }
        assert_eq!(phases(&mut Watcher::default(), &logs, 1), []);
    }

    #[test]
    fn a_turn_longer_than_the_tail_is_found() {
        let logs = Logs::new("long");
        let (_, mut file) = logs.open("20", "a.jsonl");
        write(&mut file, 0, "task_started");
        fill(&mut file, 1, TAIL * 5);
        date(&file, NOON + 60);
        let mut watcher = Watcher::default();
        assert_eq!(phases(&mut watcher, &logs, 1), [Some(Phase::Working)]);
        // Each new line tells again that it works, which ends a wait.
        write(&mut file, 2, "token_count");
        date(&file, NOON + 120);
        assert_eq!(phases(&mut watcher, &logs, 2), [Some(Phase::Working)]);
        write(&mut file, 3, "task_complete");
        fill(&mut file, 3, TAIL * 2);
        date(&file, NOON + 180);
        assert_eq!(phases(&mut watcher, &logs, 3), [Some(Phase::Done)]);
        // Nothing runs, whatever else is written.
        write(&mut file, 4, "token_count");
        date(&file, NOON + 240);
        assert_eq!(phases(&mut watcher, &logs, 4), [None]);
    }

    #[test]
    fn a_chat_from_an_older_day_is_found() {
        let logs = Logs::new("older");
        let (path, mut file) = logs.open("01", "a.jsonl");
        write(&mut file, 0, "task_complete");
        date(&file, NOON);
        for day in ["17", "18", "19", "20"] {
            let (_, mut file) = logs.open(day, "b.jsonl");
            write(&mut file, 0, "task_complete");
            date(&file, NOON);
        }
        let mut watcher = Watcher::default();
        phases(&mut watcher, &logs, 30);
        // Opening it again is no news.
        write(&mut file, 31, "session_meta");
        date(&file, NOON + 31 * 60);
        assert_eq!(phases(&mut watcher, &logs, 31), [Some(Phase::Idle)]);
        // From then on it is looked at every time.
        write(&mut file, 31, "task_started");
        date(&file, NOON + 31 * 60);
        let news = watcher.look(&logs.0, NOON + 31 * 60 + 2);
        assert_eq!(news.iter().map(|(p, f)| (p.clone(), f.phase)).collect::<Vec<_>>(), [(path, Some(Phase::Working))]);
    }
}
