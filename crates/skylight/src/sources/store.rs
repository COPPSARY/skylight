//! The list of plugins others made, at github.com/COPPSARY/skylight-plugins.
//! A maintainer looked at every version in it. The list says what each file of
//! a plugin has to be, and only files that are exactly that are installed. It
//! is read when the user browses it, and once a day while one from it is there.

use super::plugins::{self, About, Act, Listed, Logo, Mark};
use super::voice::sha256;
use super::{picture, post, web, Event};
use crate::i18n::{fill, tr};
use crate::settings::units;
use crate::views::menu::Pick;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io, thread};

const LIST: (&str, &str) = ("coppsary.github.io", "/skylight-plugins/plugins.json");
const FILES: (&str, &str) = ("raw.githubusercontent.com", "/COPPSARY/skylight-plugins");
/// Where to send a plugin.
pub const HOME: &str = "https://github.com/COPPSARY/skylight-plugins";
/// More or larger files than this are not in the list.
const MOST: (usize, u64) = (20, 512 * 1024);
/// Seconds until the list is read again by itself.
const DAY: u64 = 86400;
/// Browsing again this soon shows the same list.
const FRESH: Duration = Duration::from_secs(600);
/// Apps that are known without reading the list.
const KNOWN: &[(&str, &[&str])] = &[
    #[cfg(windows)]
    ("skylight-control", &["../../../../Local/SkylightControl/skylight-control.exe", "card"]),
];

#[derive(Clone, Debug, PartialEq)]
struct File {
    path: String,
    size: u64,
    hash: String,
}

/// One plugin as the list has it.
#[derive(Clone, Debug)]
struct Entry {
    id: String,
    name: String,
    about: About,
    /// An app brings its own plugin. Only its command was looked at.
    app: bool,
    /// None if it is not made for this system.
    command: Option<Vec<String>>,
    needs: Vec<String>,
    /// The oldest Skylight it works with.
    since: Vec<u32>,
    /// Its developer updates it.
    own: bool,
    files: Vec<File>,
}

#[derive(Debug, Default)]
struct List {
    commit: String,
    all: Vec<Entry>,
    /// Taken out, and why.
    removed: Vec<(String, String)>,
}

/// What was installed from the list.
#[derive(Clone, Debug, Default, PartialEq)]
struct Got {
    version: String,
    needs: Vec<String>,
    own: bool,
    /// The hash of each file.
    files: BTreeMap<String, String>,
}

/// What is remembered beside the settings.
#[derive(Clone, Debug, Default, PartialEq)]
struct Kept {
    /// When the list was last read, in seconds.
    read: u64,
    got: BTreeMap<String, Got>,
    /// The commands of apps in the list.
    apps: BTreeMap<String, Vec<String>>,
    /// Turned off because the list no longer has them, and why.
    off: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Reading,
    Offline,
    There,
}

enum Face {
    Bytes(Vec<u8>),
    Ready(Option<Logo>),
}

#[derive(Default)]
struct Shelf {
    list: Option<Arc<List>>,
    at: Option<Instant>,
    stage: Stage,
    reading: bool,
    /// The page is on show, so logos are wanted.
    open: bool,
    logos: BTreeMap<String, Face>,
    busy: BTreeSet<String>,
    trouble: BTreeMap<String, &'static str>,
}

static SHELF: Mutex<Option<Shelf>> = Mutex::new(None);
/// Held while the file or a folder of a plugin changes.
static HAND: Mutex<()> = Mutex::new(());

fn shelf<T>(f: impl FnOnce(&mut Shelf) -> T) -> T {
    f(SHELF.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

fn hand() -> MutexGuard<'static, ()> {
    HAND.lock().unwrap_or_else(|e| e.into_inner())
}

// Reading the list. It could be broken, so nothing in it is taken on trust.

/// 1.10 is newer than 1.9, and the same as 1.10.0.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let mut all: Vec<u32> = version.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    while all.last() == Some(&0) {
        all.pop();
    }
    Some(all)
}

fn newer(new: &str, old: &str) -> bool {
    numbers(new).zip(numbers(old)).is_some_and(|(new, old)| new > old)
}

fn good_id(id: &str) -> bool {
    let word = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    id.len() <= 40 && id.split('-').all(word) && !reserved(id)
}

/// Names that Windows gives a meaning of their own.
fn reserved(name: &str) -> bool {
    let start = name.split('.').next().unwrap_or_default().to_ascii_lowercase();
    let port = |p: &str| start.strip_prefix(p).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    matches!(start.as_str(), "con" | "prn" | "aux" | "nul") || port("com") || port("lpt")
}

/// Whether a path stays in the folder of its plugin.
fn good_path(path: &str) -> bool {
    let part = |p: &str| {
        p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            && p.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') && !p.ends_with('.') && !reserved(p)
    };
    path.len() <= 200 && path.split('/').count() <= 4 && path.split('/').all(part)
}

fn good_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn hash(bytes: &[u8]) -> String {
    sha256(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn texts(v: &Value, most: usize) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|t| Some(plugins::plain(t.as_str()?, most))).filter(|t| !t.is_empty()).collect()
}

fn entry(v: &Value) -> Option<Entry> {
    let id = v["id"].as_str().filter(|id| good_id(id))?.to_string();
    let app = match v["kind"].as_str()? {
        "app" => true,
        "folder" => false,
        _ => return None,
    };
    let about = plugins::about(v);
    let name = v["name"].as_str().map(|n| plugins::plain(n, 40)).filter(|n| !n.is_empty())?;
    let command = plugins::words(&v["command"][plugins::SYSTEM]);
    if command.as_ref().is_some_and(|c| units(&plugins::shown(c)) > plugins::SHOWN) {
        return None;
    }
    let mut files = vec![];
    for f in v["files"].as_array()? {
        let (path, size, hash) = (f["path"].as_str()?, f["size"].as_u64()?, f["sha256"].as_str()?);
        if !good_path(path) || !good_hash(hash) {
            return None;
        }
        files.push(File { path: path.into(), size, hash: hash.into() });
    }
    let names: BTreeSet<_> = files.iter().map(|f| f.path.to_ascii_lowercase()).collect();
    let small = files.len() <= MOST.0 && files.iter().try_fold(0u64, |all, f| all.checked_add(f.size)).is_some_and(|all| all <= MOST.1);
    let whole = if app { about.website.is_some() } else { numbers(&about.version).is_some() && names.contains("plugin.json") };
    let since = numbers(v["skylight"].as_str()?)?;
    (names.len() == files.len() && small && whole)
        .then(|| Entry { id, name, about, app, command, needs: texts(&v["needs"], 24), since, own: app || v["updates"] != "skylight", files })
}

fn list(bytes: &[u8]) -> Option<List> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let commit = v["commit"].as_str().filter(|c| c.len() == 40 && c.bytes().all(|b| b.is_ascii_hexdigit()))?;
    if v["schema"] != 1 {
        return None;
    }
    let mut seen = BTreeSet::new();
    let all = v["plugins"].as_array()?.iter().filter_map(entry).filter(|e| seen.insert(e.id.clone())).take(500).collect();
    let removed = v["removed"].as_array().into_iter().flatten().filter_map(|r| {
        Some((r["id"].as_str().filter(|id| good_id(id))?.into(), plugins::plain(r["why"].as_str()?, 120)))
    });
    Some(List { commit: commit.into(), all, removed: removed.collect() })
}

// What is remembered.

fn kept_file() -> PathBuf {
    plugins::folder().with_file_name("store.json")
}

fn load(file: &Path) -> Kept {
    let v: Value = fs::read(file).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    let each = |what: &str| v[what].as_object().cloned().unwrap_or_default().into_iter().filter(|(id, _)| good_id(id));
    Kept {
        read: v["read"].as_u64().unwrap_or(0),
        got: each("got").map(|(id, g)| {
            let files = g["files"].as_object().into_iter().flatten().filter(|(path, _)| good_path(path));
            let files = files.filter_map(|(path, hash)| Some((path.clone(), hash.as_str()?.into()))).collect();
            let version = g["version"].as_str().unwrap_or_default().into();
            (id, Got { version, needs: texts(&g["needs"], 24), own: g["own"] == true, files })
        }).collect(),
        apps: each("apps").filter_map(|(id, c)| Some((id, plugins::words(&c)?))).collect(),
        off: each("off").filter_map(|(id, why)| Some((id, why.as_str()?.into()))).collect(),
    }
}

fn save(file: &Path, kept: &Kept) -> io::Result<()> {
    let got: BTreeMap<_, _> = kept.got.iter().map(|(id, g)| {
        (id, json!({ "version": g.version, "needs": g.needs, "own": g.own, "files": g.files }))
    }).collect();
    let all = json!({ "read": kept.read, "got": got, "apps": kept.apps, "off": kept.off });
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("json.new");
    fs::write(&new, serde_json::to_vec_pretty(&all)?)?;
    fs::rename(new, file)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs())
}

/// Whether the files are still those that were installed.
fn whole(folder: &Path, got: &Got) -> bool {
    !got.files.is_empty() && got.files.iter().all(|(path, was)| {
        let file = folder.join(path);
        fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= MOST.1) && fs::read(file).is_ok_and(|b| hash(&b) == *was)
    })
}

// Installing.

const NOT_REACHED: &str = "Could not be downloaded. Try again";
const NOT_SAME: &str = "Its files are not the ones that were looked at, so nothing was installed";
const IN_THE_WAY: &str = "You have a plugin with this name already";
const NOT_SAVED: &str = "Could not be saved in the plugins folder";
const CHANGED: &str = "It changed meanwhile. Look at it again";

/// Where a plugin waits until all of it is there. No plugin starts with a dot.
fn waiting(plugins: &Path, id: &str) -> PathBuf {
    plugins.join(format!(".new-{id}"))
}

/// Puts a downloaded plugin in place of the version that is there, if one is.
/// Whatever goes wrong, that one stays.
fn place(e: &Entry, plugins: &Path, was: Option<&Got>) -> Result<Got, &'static str> {
    let to = plugins.join(&e.id);
    if was.is_none() && to.join("plugin.json").exists() {
        return Err(IN_THE_WAY);
    }
    let before = was.map(|w| w.files.keys().cloned().collect()).unwrap_or_default();
    let old = plugins.join(format!(".old-{}", e.id));
    swap(&waiting(plugins, &e.id), &to, &old, before, &e.files).map_err(|_| NOT_SAVED)?;
    let files = e.files.iter().map(|f| (f.path.clone(), f.hash.clone())).collect();
    Ok(Got { version: e.about.version.clone(), needs: e.needs.clone(), own: e.own, files })
}

fn download(fetch: &dyn Fn(&str) -> Option<Vec<u8>>, e: &Entry, new: &Path) -> Result<(), &'static str> {
    let _ = fs::remove_dir_all(new);
    for f in &e.files {
        let bytes = fetch(&f.path).ok_or(NOT_REACHED)?;
        if bytes.len() as u64 != f.size || hash(&bytes) != f.hash {
            return Err(NOT_SAME);
        }
        // The command the user saw is the one that will run.
        if f.path == "plugin.json" && plugins::command(&bytes) != e.command {
            return Err(NOT_SAME);
        }
        let file = new.join(&f.path);
        let save = || -> io::Result<()> {
            fs::create_dir_all(file.parent().unwrap_or(new))?;
            fs::write(&file, bytes)
        };
        save().map_err(|_| NOT_SAVED)?;
    }
    Ok(())
}

fn shift(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to.parent().unwrap_or(to))?;
    fs::rename(from, to)
}

/// Replaces the files in `before` with the new ones. What the plugin wrote
/// itself stays. All of it happens, or nothing.
fn swap(new: &Path, to: &Path, old: &Path, before: BTreeSet<String>, files: &[File]) -> io::Result<()> {
    let _ = fs::remove_dir_all(old);
    let mut out: BTreeSet<String> = before;
    out.extend(files.iter().map(|f| f.path.clone()));
    let (mut gone, mut put) = (vec![], vec![]);
    let mut go = || -> io::Result<()> {
        for path in out.iter().filter(|p| to.join(p).symlink_metadata().is_ok()) {
            shift(&to.join(path), &old.join(path))?;
            gone.push(path.clone());
        }
        for f in files {
            shift(&new.join(&f.path), &to.join(&f.path))?;
            put.push(f.path.clone());
        }
        Ok(())
    };
    let done = go();
    if done.is_err() {
        for path in &put {
            let _ = fs::remove_file(to.join(path));
        }
        for path in &gone {
            let _ = shift(&old.join(path), &to.join(path));
        }
    }
    let _ = fs::remove_dir_all(old);
    done
}

/// Deletes what was installed, and nothing else.
fn take(folder: &Path, got: &Got) -> io::Result<()> {
    // Without this one it is no plugin any more, even if another cannot go.
    let first = got.files.keys().filter(|p| *p == "plugin.json");
    for path in first.chain(got.files.keys().filter(|p| *p != "plugin.json")) {
        match fs::remove_file(folder.join(path)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut up = Path::new(path).parent();
        while let Some(dir) = up.filter(|d| !d.as_os_str().is_empty()) {
            let _ = fs::remove_dir(folder.join(dir));
            up = dir.parent();
        }
    }
    let _ = fs::remove_dir(folder);
    Ok(())
}

// What the settings do.

/// The page with the list is on show.
pub fn open() {
    let old = shelf(|s| {
        s.open = true;
        s.at.is_none_or(|at| at.elapsed() > FRESH)
    });
    if old {
        read(false, true);
    } else {
        thread::spawn(faces);
    }
}

pub fn close() {
    shelf(|s| {
        s.open = false;
        s.logos.clear();
        s.trouble.clear();
    });
}

/// A plugin ran. Looks for new versions if that was long ago. Whoever has
/// nothing from the list never gets this far.
pub fn due(look: bool, by_itself: bool) {
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    if !look || next.is_some_and(|at| at > Instant::now()) {
        return;
    }
    *next = Some(Instant::now() + Duration::from_secs(3600));
    let kept = load(&kept_file());
    if !kept.got.is_empty() && now().abs_diff(kept.read) >= DAY {
        read(by_itself, false);
    }
}

/// Reads the list, on a thread that ends after it.
pub fn read(by_itself: bool, tell: bool) {
    let first = shelf(|s| {
        let first = !std::mem::replace(&mut s.reading, true);
        if first && s.list.is_none() {
            s.stage = Stage::Reading;
        }
        first
    });
    if !first {
        return;
    }
    if tell {
        post(Event::Store);
    }
    thread::spawn(move || {
        let found = web::get(LIST.0, LIST.1).ok().and_then(|b| list(&b)).map(Arc::new);
        if let Some(found) = &found {
            note(found);
        }
        shelf(|s| {
            s.reading = false;
            s.stage = if found.is_some() { Stage::There } else { Stage::Offline };
            if found.is_some() {
                (s.list, s.at) = (found.clone(), Some(Instant::now()));
            }
        });
        post(Event::Store);
        if let Some(found) = found.filter(|_| by_itself) {
            let kept = load(&kept_file());
            for e in found.all.iter().filter(|e| quiet(e, &kept, &plugins::folder())) {
                if shelf(|s| s.busy.insert(e.id.clone())) {
                    work(&found, e, false);
                }
            }
        }
        faces();
    });
}

/// Whether a new version may come without a click: nothing the user agreed to
/// is different, and nobody changed the files.
fn quiet(e: &Entry, kept: &Kept, plugins: &Path) -> bool {
    let folder = plugins.join(&e.id);
    let same = fs::read(folder.join("plugin.json")).is_ok_and(|t| plugins::command(&t) == e.command);
    kept.got.get(&e.id).is_some_and(|got| {
        !e.own && same && fits(e).is_ok() && newer(&e.about.version, &got.version) && got.needs == e.needs && whole(&folder, got)
    })
}

/// Remembers what the new list says, and turns off what was taken out of it.
fn note(found: &List) {
    let _hand = hand();
    let mut kept = load(&kept_file());
    kept.read = now();
    kept.apps = found.all.iter().filter(|e| e.app).filter_map(|e| Some((e.id.clone(), e.command.clone()?))).collect();
    kept.off = found.removed.iter().filter(|(id, _)| !plugins::built_in(id)).filter(|(id, _)| kept.got.contains_key(id) || KNOWN.iter().any(|k| k.0 == id)).cloned().collect();
    for id in kept.off.keys() {
        let _ = plugins::allow(id, None);
    }
    let _ = save(&kept_file(), &kept);
}

/// The logos for the page, one after the other.
fn faces() {
    let Some(list) = shelf(|s| s.list.clone()) else { return };
    for (n, e) in list.all.iter().enumerate() {
        let Some(logo) = e.files.iter().find(|f| f.path == "logo.png") else { continue };
        if !shelf(|s| s.open && !s.logos.contains_key(&e.id)) {
            continue;
        }
        let bytes = fetch(&list.commit, &e.id, &logo.path).filter(|b| hash(b) == logo.hash);
        shelf(|s| {
            if s.open {
                s.logos.insert(e.id.clone(), bytes.map_or(Face::Ready(None), Face::Bytes));
            }
        });
        if n % 4 == 3 {
            post(Event::Store);
        }
    }
    post(Event::Store);
}

fn fetch(commit: &str, id: &str, path: &str) -> Option<Vec<u8>> {
    web::get(FILES.0, &format!("{}/{commit}/plugins/{id}/{path}", FILES.1)).ok()
}

/// Installs or updates it and turns it on, after a click beside `command`.
pub fn install(id: &str, command: &[String]) {
    let Some(list) = shelf(|s| s.list.clone()) else { return };
    let Some(e) = list.all.iter().find(|e| e.id == id && !e.app).cloned() else { return };
    if e.command.as_deref() != Some(command) {
        shelf(|s| s.trouble.insert(id.into(), CHANGED));
        return;
    }
    if shelf(|s| s.busy.insert(e.id.clone())) {
        thread::spawn(move || {
            work(&list, &e, true);
        });
    }
}

fn work(list: &List, e: &Entry, clicked: bool) {
    let folder = plugins::folder();
    let new = waiting(&folder, &e.id);
    // The window waits for whoever holds the hand, so not while downloading.
    let done = download(&|path| fetch(&list.commit, &e.id, path), e, &new).and_then(|()| {
        let _hand = hand();
        let mut kept = load(&kept_file());
        kept.got.insert(e.id.clone(), place(e, &folder, kept.got.get(&e.id))?);
        kept.off.remove(&e.id);
        save(&kept_file(), &kept).map_err(|_| NOT_SAVED)?;
        // By itself, what is off stays off.
        if clicked { plugins::allow(&e.id, e.command.clone()).map_err(|_| NOT_SAVED) } else { Ok(()) }
    });
    let _ = fs::remove_dir_all(&new);
    shelf(|s| {
        s.busy.remove(&e.id);
        match done {
            Ok(()) => s.trouble.remove(&e.id),
            Err(why) => s.trouble.insert(e.id.clone(), why),
        }
    });
    post(Event::Store);
}

pub fn remove(id: &str) -> io::Result<()> {
    // Not while it is being updated.
    if shelf(|s| s.busy.contains(id)) {
        return Ok(());
    }
    let _hand = hand();
    let mut kept = load(&kept_file());
    let Some(got) = kept.got.get(id) else { return Ok(()) };
    plugins::allow(id, None)?;
    take(&plugins::folder().join(id), got)?;
    plugins::knobs::forget(id)?;
    kept.got.remove(id);
    kept.off.remove(id);
    save(&kept_file(), &kept)
}

/// Whether it works here, or why not.
fn fits(e: &Entry) -> Result<(), String> {
    if e.command.is_none() {
        Err(tr("Not made for this system").into())
    } else if numbers(env!("CARGO_PKG_VERSION")).is_none_or(|here| here < e.since) {
        Err(tr("Needs a newer Skylight").into())
    } else {
        Ok(())
    }
}

fn button(text: &str, main: bool, pick: Pick) -> Option<Act> {
    Some(Act::Do { text: text.into(), main, pick })
}

/// The rows of the page, and whether the list could be read.
pub fn offers() -> (Stage, Vec<Listed>) {
    let kept = load(&kept_file());
    let folder = plugins::folder();
    shelf(|s| {
        let Some(list) = s.list.clone() else { return (s.stage, vec![]) };
        let rows = list.all.iter().map(|e| {
            let logo = s.logos.get_mut(&e.id).and_then(|face| {
                if let Face::Bytes(bytes) = face {
                    *face = Face::Ready(picture::logo_in(bytes).map(Arc::new));
                }
                if let Face::Ready(logo) = face { logo.clone() } else { None }
            });
            let mut row = offer(e, &kept, &folder, s.busy.contains(&e.id));
            if let Some(why) = s.trouble.get(&e.id) {
                row.note = tr(why).into();
            }
            Listed { logo, ..row }
        });
        // With an old list there is something to show, even offline.
        (Stage::There, rows.collect())
    })
}

fn offer(e: &Entry, kept: &Kept, plugins: &Path, busy: bool) -> Listed {
    let folder = plugins.join(&e.id);
    let there = folder.join("plugin.json").exists();
    let act = if busy {
        Some(Act::Say(tr("Installing\u{2026}").into()))
    } else if plugins::built_in(&e.id) {
        Some(Act::Say(tr("Comes with Skylight").into()))
    } else if e.app && there {
        Some(Act::Say(tr("Added").into()))
    } else if let (false, Some(got)) = (e.app, kept.got.get(&e.id)) {
        let command = e.command.clone().unwrap_or_default();
        if !e.own && fits(e).is_ok() && newer(&e.about.version, &got.version) {
            button(tr("Update"), true, Pick::Install(e.id.clone(), command))
        } else if !e.own && fits(e).is_ok() && !whole(&folder, got) {
            button(tr("Install again"), true, Pick::Install(e.id.clone(), command))
        } else {
            button(tr("Remove"), false, Pick::Uninstall(e.id.clone()))
        }
    } else if there {
        Some(Act::Say(tr("Added by you").into()))
    } else if let Err(why) = fits(e) {
        Some(Act::Say(why))
    } else if e.app {
        e.about.website.clone().and_then(|site| button(tr("Get it"), true, Pick::PluginSite(site)))
    } else {
        button(tr("Install"), true, Pick::Install(e.id.clone(), e.command.clone().unwrap_or_default()))
    };
    let mut note = match &e.command {
        _ if e.app => tr("An app that adds itself. Only its entry here was looked at").into(),
        Some(command) => fill(tr("Runs {command}"), &[("command", &plugins::shown(command))]),
        None => String::new(),
    };
    if !e.needs.is_empty() {
        let needs = fill(tr("Needs {programs}"), &[("programs", &e.needs.join(", "))]);
        note = [note, needs].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
    }
    Listed {
        id: e.id.clone(), name: e.name.clone(), about: e.about.clone(), logo: None, on: false, command: None, settings: vec![], alone: false, note,
        mark: Mark::Checked, act, offered: true,
    }
}

/// Adds to the user's own plugins what the list knows about them.
pub fn judge(all: &mut [Listed]) {
    let kept = load(&kept_file());
    let list = shelf(|s| s.list.clone());
    let busy = shelf(|s| s.busy.clone());
    for p in all {
        if plugins::built_in(&p.id) {
            p.mark = Mark::Checked;
            continue;
        }
        let known = KNOWN.iter().find(|k| k.0 == p.id).map(|k| k.1.iter().map(|w| w.to_string()).collect());
        let app = kept.apps.get(&p.id).cloned().or(known);
        let got = kept.got.get(&p.id);
        let folder = plugins::folder().join(&p.id);
        let checked = got.map_or_else(|| p.command.is_some() && app == p.command, |got| whole(&folder, got));
        let poses = plugins::poses(&p.name) || plugins::poses(&p.about.author);
        p.mark = if checked { Mark::Checked } else if poses { Mark::Doubt } else { Mark::None };
        if checked && got.is_none_or(|got| got.own) {
            p.about.own = true;
        }
        if let Some(why) = kept.off.get(&p.id) {
            p.note = fill(tr("Turned off: {why}"), &[("why", why)]);
            continue;
        }
        let Some(got) = got else { continue };
        if busy.contains(&p.id) {
            p.act = Some(Act::Say(tr("Installing\u{2026}").into()));
            continue;
        }
        let new = list.iter().flat_map(|l| &l.all).find(|e| e.id == p.id && !e.own && fits(e).is_ok() && newer(&e.about.version, &got.version));
        let Some((e, command)) = new.and_then(|e| Some((e, e.command.clone()?))) else { continue };
        p.act = button(tr("Update"), true, Pick::Install(e.id.clone(), command.clone()));
        // The user agrees to what is new.
        if p.command.as_ref() != Some(&command) {
            p.note = fill(tr("The new version runs {command}"), &[("command", &plugins::shown(&command))]);
        } else if e.needs != got.needs {
            p.note = fill(tr("The new version needs {programs}"), &[("programs", &e.needs.join(", "))]);
        }
        if let Some(why) = shelf(|s| s.trouble.get(&p.id).copied()) {
            p.note = tr(why).into();
        }
    }
}

/// Whether one of the plugins came from the list.
pub fn any() -> bool {
    !load(&kept_file()).got.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("skylight-store-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn read(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.0.join(path)).ok()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    type Files = Vec<(&'static str, String)>;

    fn files(version: &str, main: &str) -> Files {
        let manifest = json!({ "name": "Mine", "version": version, "command": ["python", "main.py"] }).to_string();
        vec![("plugin.json", manifest), ("main.py", main.into()), ("lib/more.py", "more".into())]
    }

    fn made(version: &str, files: &Files) -> Value {
        let files: Vec<_> = files.iter().map(|(p, t)| json!({ "path": p, "size": t.len(), "sha256": hash(t.as_bytes()) })).collect();
        json!({
            "id": "mine", "kind": "folder", "name": "Mine", "author": "Dara", "version": version, "skylight": "0.8.6",
            "command": { "windows": ["python", "main.py"], "macos": ["python", "main.py"], "linux": ["python", "main.py"] },
            "updates": "skylight", "needs": ["Python"], "files": files,
        })
    }

    fn get(files: &Files) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
        |path| files.iter().find(|f| f.0 == path).map(|f| f.1.clone().into_bytes())
    }

    fn bring(fetch: &dyn Fn(&str) -> Option<Vec<u8>>, e: &Entry, plugins: &Path, was: Option<&Got>) -> Result<Got, &'static str> {
        let new = waiting(plugins, &e.id);
        let done = download(fetch, e, &new).and_then(|()| place(e, plugins, was));
        let _ = fs::remove_dir_all(new);
        done
    }

    fn with(v: &Value, at: &str, new: Value) -> Value {
        let mut v = v.clone();
        *v.pointer_mut(at).unwrap() = new;
        v
    }

    #[test]
    fn versions_are_numbers() {
        assert!(newer("1.10", "1.9") && newer("2", "1.9.9") && newer("1.0.1", "1"));
        assert!(!newer("1.0", "1") && !newer("1", "1.0.0") && !newer("1.0", "1.1") && !newer("x", "1") && !newer("2", ""));
    }

    #[test]
    fn a_path_stays_in_its_folder() {
        for good in ["main.py", "a/b/c/d.py", "LICENSE", "_a.py", "a-b.c.d"] {
            assert!(good_path(good), "{good}");
        }
        for bad in ["", "..", "../a", "a/../b", "/a", "a//b", "a/", "C:/a", "c:a", "a\\b", ".env", "a/.b", "nul", "aux.py", "COM1.txt", "a.", "a b", "\u{e9}", "a/b/c/d/e"] {
            assert!(!good_path(bad), "{bad}");
        }
        for bad in ["", "Mine", "a_b", "-a", "a--b", "..", "a/b", "con", "lpt1"] {
            assert!(!good_id(bad), "{bad}");
        }
        assert!(good_id("skylight-control") && good_id("7"));
    }

    #[test]
    fn a_broken_entry_does_not_spoil_the_list() {
        let good = made("1.0", &files("1.0", "1"));
        assert!(entry(&good).is_some_and(|e| e.command == Some(vec!["python".into(), "main.py".into()]) && !e.own));
        let long: Vec<_> = (0..21).map(|n| json!({ "path": format!("{n}.py"), "size": 1, "sha256": hash(b"1") })).collect();
        for bad in [
            with(&good, "/id", json!("../mine")), with(&good, "/files/1/path", json!("../../main.py")), with(&good, "/files/1/size", json!(9999999)),
            with(&good, "/files/1/size", json!(u64::MAX)), with(&good, "/files/1/sha256", json!("abc")), with(&good, "/files/1/path", json!("PLUGIN.json")),
            with(&good, "/files", json!([])), with(&good, "/files", json!(long)), with(&good, "/version", json!("one")), with(&good, "/kind", json!("exe")),
            with(&good, "/skylight", json!("new")), with(&good, &format!("/command/{}", plugins::SYSTEM), json!(["x".repeat(70)])),
        ] {
            assert!(entry(&bad).is_none(), "{bad}");
        }
        let whole = json!({ "schema": 1, "commit": "a".repeat(40), "plugins": [with(&good, "/id", json!("A")), good, good], "removed": [{ "id": "bad", "why": "It\nlied" }, { "id": "../x", "why": "" }] });
        let read = list(whole.to_string().as_bytes()).unwrap();
        assert_eq!((read.all.len(), read.removed), (1, vec![("bad".into(), "It lied".into())]));
        for bad in [with(&whole, "/schema", json!(2)), with(&whole, "/commit", json!("main")), json!("<html>")] {
            assert!(list(bad.to_string().as_bytes()).is_none());
        }
    }

    #[test]
    fn only_the_right_files_are_installed() {
        let dir = Place::new("right");
        let sent = files("1.0", "one");
        let e = entry(&made("1.0", &sent)).unwrap();
        let other = |path: &'static str, text: &str| -> Files { sent.iter().map(|f| if f.0 == path { (path, text.into()) } else { f.clone() }).collect() };
        for (bad, why) in [(other("main.py", "two"), NOT_SAME), (other("main.py", "on"), NOT_SAME), (sent[..2].to_vec(), NOT_REACHED)] {
            assert_eq!(bring(&get(&bad), &e, &dir.0, None).err(), Some(why));
            assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0, "something was left");
        }
        // The list has another command than the plugin itself.
        let lied = Entry { command: Some(vec!["python".into(), "other.py".into()]), ..e.clone() };
        assert_eq!(bring(&get(&sent), &lied, &dir.0, None).err(), Some(NOT_SAME));
        let got = bring(&get(&sent), &e, &dir.0, None).unwrap();
        assert!(whole(&dir.0.join("mine"), &got));
        assert_eq!(dir.read("mine/lib/more.py").as_deref(), Some("more"));
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        fs::write(dir.0.join("mine/main.py"), "new").unwrap();
        assert!(!whole(&dir.0.join("mine"), &got));
    }

    #[test]
    fn one_added_by_hand_stays() {
        let dir = Place::new("hand");
        let sent = files("1.0", "one");
        let e = entry(&made("1.0", &sent)).unwrap();
        fs::create_dir_all(dir.0.join("mine")).unwrap();
        fs::write(dir.0.join("mine/plugin.json"), "{}").unwrap();
        assert_eq!(bring(&get(&sent), &e, &dir.0, None).err(), Some(IN_THE_WAY));
        assert_eq!(dir.read("mine/plugin.json").as_deref(), Some("{}"));
        assert!(matches!(offer(&e, &Kept::default(), &dir.0, false).act, Some(Act::Say(_))));
        // What a removed one had written is no plugin.
        fs::remove_file(dir.0.join("mine/plugin.json")).unwrap();
        fs::write(dir.0.join("mine/clicks.txt"), "3").unwrap();
        bring(&get(&sent), &e, &dir.0, None).unwrap();
        assert_eq!(dir.read("mine/clicks.txt").as_deref(), Some("3"));
    }

    #[test]
    fn an_update_keeps_what_the_plugin_wrote() {
        let dir = Place::new("update");
        let (one, mut two) = (files("1.0", "one"), files("1.1", "two"));
        let first = entry(&made("1.0", &one)).unwrap();
        let got = bring(&get(&one), &first, &dir.0, None).unwrap();
        fs::write(dir.0.join("mine/clicks.txt"), "3").unwrap();
        two.pop();
        let second = entry(&made("1.1", &two)).unwrap();
        // It breaks off: all is as before.
        assert_eq!(bring(&get(&two[..1].to_vec()), &second, &dir.0, Some(&got)).err(), Some(NOT_REACHED));
        assert!(whole(&dir.0.join("mine"), &got));
        // So it does when a file cannot be moved: a folder is where one belongs.
        let files = [File { path: "main.py".into(), size: 3, hash: hash(b"two") }, File { path: "gone.py".into(), size: 0, hash: hash(b"") }];
        fs::create_dir_all(dir.0.join("new")).unwrap();
        fs::write(dir.0.join("new/main.py"), "two").unwrap();
        assert!(swap(&dir.0.join("new"), &dir.0.join("mine"), &dir.0.join("old"), got.files.keys().cloned().collect(), &files).is_err());
        assert!(whole(&dir.0.join("mine"), &got), "the old version did not come back");
        fs::remove_dir_all(dir.0.join("new")).unwrap();
        let new = bring(&get(&two), &second, &dir.0, Some(&got)).unwrap();
        assert!(whole(&dir.0.join("mine"), &new));
        assert_eq!((dir.read("mine/main.py").as_deref(), dir.read("mine/lib/more.py")), (Some("two"), None));
        assert_eq!(dir.read("mine/clicks.txt").as_deref(), Some("3"));
        take(&dir.0.join("mine"), &new).unwrap();
        assert_eq!((dir.read("mine/main.py"), dir.read("mine/clicks.txt").as_deref()), (None, Some("3")));
    }

    #[test]
    fn it_updates_by_itself_only_when_nothing_was_agreed_to_anew() {
        let dir = Place::new("quiet");
        let one = files("1.0", "one");
        let got = bring(&get(&one), &entry(&made("1.0", &one)).unwrap(), &dir.0, None).unwrap();
        let kept = Kept { got: [("mine".into(), got)].into(), ..Kept::default() };
        let new = made("1.1", &files("1.1", "two"));
        let may = |v: Value| quiet(&entry(&v).unwrap(), &kept, &dir.0);
        assert!(may(new.clone()));
        assert!(!may(made("1.0", &one)));
        assert!(!may(with(&new, "/updates", json!("own"))));
        assert!(!may(with(&new, "/needs", json!(["Python", "Docker"]))));
        assert!(!may(with(&new, "/skylight", json!("99.0.0"))));
        assert!(!may(with(&new, &format!("/command/{}", plugins::SYSTEM), json!(["python", "main.py", "more"]))));
        fs::write(dir.0.join("mine/main.py"), "changed").unwrap();
        assert!(!may(new.clone()));
        // With a click it does.
        let row = offer(&entry(&new).unwrap(), &kept, &dir.0, false);
        assert!(matches!(row.act, Some(Act::Do { pick: Pick::Install(..), .. })));
    }

    #[test]
    fn the_file_beside_the_settings_is_read_back() {
        let dir = Place::new("kept");
        let file = dir.0.join("store.json");
        assert_eq!(load(&file), Kept::default());
        let got = Got { version: "1.0".into(), needs: vec!["Python".into()], own: true, files: [("main.py".into(), hash(b""))].into() };
        let kept = Kept { read: 7, got: [("mine".into(), got)].into(), apps: [("app".into(), vec!["/a".into()])].into(), off: [("bad".into(), "why".into())].into() };
        save(&file, &kept).unwrap();
        assert_eq!(load(&file), kept);
        // Nothing outside the folder is ever deleted because of this file.
        fs::write(&file, r#"{"got": {"mine": {"files": {"../../a": "x", "b": "y"}}, "../c": {}}}"#).unwrap();
        let read = load(&file);
        assert_eq!(read.got.keys().collect::<Vec<_>>(), ["mine"]);
        assert_eq!(read.got["mine"].files.keys().collect::<Vec<_>>(), ["b"]);
    }
}
