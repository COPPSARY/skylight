//! A second process for what loads much of Windows into memory: the shell, for
//! names and icons, the names on the taskbar, and the search index. It starts when
//! something is asked, and ends soon after, so the dock itself stays small.
//!
//! Both sides talk in lines of JSON.

use crate::ask::wifi::{No, Wifi};
use crate::event::{post, Event};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// How long it stays for the next question.
const STAY: Duration = Duration::from_secs(6);

/// The side that asks.
#[derive(Default)]
pub struct Helper {
    child: Option<(Child, ChildStdin)>,
    asked: Option<Instant>,
    /// Kept for as long as someone may ask at any moment, such as while typing.
    pub hold: bool,
}

impl Helper {
    pub fn ask(&mut self, what: &Value) {
        self.asked = Some(Instant::now());
        for _ in 0..2 {
            if self.child.is_none() {
                self.child = start().ok();
            }
            let Some((_, to)) = &mut self.child else { return };
            if writeln!(to, "{what}").and_then(|_| to.flush()).is_ok() {
                return;
            }
            // It ended by itself, so a new one is needed.
            self.child = None;
        }
    }

    /// Lets it end when nothing was asked for a while. True while it is there.
    pub fn rest(&mut self) -> bool {
        if !self.hold && self.asked.is_none_or(|a| a.elapsed() >= STAY) {
            if let Some((mut child, to)) = self.child.take() {
                drop(to);
                // Gone in a moment, as it has nothing more to read.
                std::thread::spawn(move || child.wait());
            }
        }
        self.child.is_some()
    }

    /// So that what it starts may come to the front.
    pub fn id(&self) -> Option<u32> {
        self.child.as_ref().map(|c| c.0.id())
    }
}

fn start() -> std::io::Result<(Child, ChildStdin)> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg("helper")
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let missing = || std::io::Error::other("no pipe");
    let to = child.stdin.take().ok_or_else(missing)?;
    let from = child.stdout.take().ok_or_else(missing)?;
    std::thread::Builder::new().stack_size(128 << 10).spawn(move || {
        for line in BufReader::new(from).lines() {
            let Ok(line) = line else { return };
            if let Ok(v) = serde_json::from_str(&line) {
                post(Event::Help(v));
            }
        }
    })?;
    Ok((child, to))
}

pub fn hex(all: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    all.iter().flat_map(|b| [DIGITS[*b as usize >> 4] as char, DIGITS[*b as usize & 15] as char]).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    let one = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    text.as_bytes().chunks(2).map(|p| Some(one(p[0])? << 4 | one(*p.get(1)?)?)).collect()
}

/// On a thread of its own, which does not hold up Windows while it waits.
fn apart<T: Send + 'static>(what: impl FnOnce() -> T + Send + 'static) -> std::thread::JoinHandle<T> {
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        what()
    })
}

/// Finds pictures only, several at once, so that a search does not wait for them.
/// What was asked last comes first, as it is what is in sight.
#[derive(Default)]
struct Faces {
    wanted: Arc<(Mutex<Vec<VecDeque<String>>>, Condvar)>,
    begun: bool,
}

impl Faces {
    const HANDS: usize = 3;

    fn ask(&mut self, ids: VecDeque<String>, side: u32) {
        if !std::mem::replace(&mut self.begun, true) {
            for _ in 0..Self::HANDS {
                let wanted = self.wanted.clone();
                let _ = std::thread::Builder::new().stack_size(512 << 10).spawn(move || Self::work(&wanted, side));
            }
        }
        if let Ok(mut all) = self.wanted.0.lock() {
            all.push(ids);
        }
        self.wanted.1.notify_all();
    }

    fn work((all, more): &(Mutex<Vec<VecDeque<String>>>, Condvar), side: u32) {
        let shell = crate::shell::Shell::open();
        loop {
            let Ok(mut wanted) = all.lock() else { return };
            let id = loop {
                match wanted.last_mut().map(VecDeque::pop_front) {
                    Some(Some(id)) => break id,
                    Some(None) => drop(wanted.pop()),
                    None => match more.wait(wanted) {
                        Ok(w) => wanted = w,
                        Err(_) => return,
                    },
                }
            };
            drop(wanted);
            if let Some((pixels, side)) = shell.icon("", &id, "", 0, side) {
                tell(&json!({ "for": format!("find:{id}"), "side": side, "pixels": hex(&pixels) }));
            }
        }
    }
}

/// False once nobody listens any more.
fn tell(what: &Value) -> bool {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{what}").and_then(|_| out.flush()).is_ok()
}

/// The side that answers, until nobody asks any more.
pub fn run() {
    let mut shell = crate::shell::Shell::open();
    let mut ask = crate::ask::Ask::default();
    let mut faces = Faces::default();
    let mut lines = std::io::stdin().lock().lines();
    while let Some(Ok(line)) = lines.next() {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let text = |what: &str| v[what].as_str().unwrap_or_default();
        let answer = match text("do") {
            "bar" => json!({ "bar": shell.bar(), "full": crate::shell::full() }),
            "tray" => {
                let side = v["side"].as_u64().unwrap_or(48) as u32;
                let stay = v["stay"].as_bool().unwrap_or(false);
                let Some(all) = apart(move || crate::tray::list(side, stay)).join().ok().flatten() else {
                    shell.tray();
                    continue;
                };
                let one = |i: crate::tray::Icon| json!({ "name": i.name, "nth": i.nth, "side": side, "pixels": i.picture.map(|p| hex(&p)) });
                json!({ "tray": all.into_iter().map(one).collect::<Vec<_>>() })
            }
            "press" => {
                let (name, right, stay) = (text("name").to_string(), v["right"].as_bool() == Some(true), v["stay"].as_bool() == Some(true));
                let nth = v["nth"].as_u64().unwrap_or(0) as usize;
                // It waits for as long as a menu is open.
                apart(move || drop(crate::tray::click(&name, nth, right, stay)));
                continue;
            }
            "icon" => {
                let side = v["side"].as_u64().unwrap_or(64) as u32;
                let found = shell.icon(text("icon"), text("id"), text("exe"), v["window"].as_i64().unwrap_or(0), side);
                let mut a = json!({ "for": text("key"), "name": shell.name(text("id"), text("exe")) });
                if let Some((pixels, side)) = found {
                    a["side"] = json!(side);
                    a["pixels"] = json!(hex(&pixels));
                }
                a
            }
            "faces" => {
                let ids = v["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(Into::into)).collect();
                faces.ask(ids, v["side"].as_u64().unwrap_or(64) as u32);
                continue;
            }
            "join" => {
                let (name, profile, key) = (text("name").to_string(), text("profile").to_string(), v["key"].as_str().map(str::to_string));
                // It takes some seconds, in which others are answered.
                apart(move || {
                    let done = Wifi::open().map_or(Err(No::Other), |w| w.join(&name, &profile, key.as_deref()));
                    tell(&json!({ "joined": name, "ok": done.is_ok(), "key": done == Err(No::Key) }))
                });
                continue;
            }
            "drop" => {
                let files: Vec<&str> = v["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).collect();
                match if text("id").is_empty() { shell.bin(&files) } else { shell.with(text("id"), text("exe"), &files) } {
                    Ok(()) => json!({ "full": crate::shell::full() }),
                    Err(_) => json!({ "failed": text("name") }),
                }
            }
            "look" => match crate::shell::inside(text("folder")) {
                Some((all, more)) => json!({ "inside": all, "more": more, "folder": text("folder") }),
                None => json!({ "failed": text("name") }),
            },
            "into" => {
                let files: Vec<&str> = v["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).collect();
                match shell.put(text("folder"), &files) {
                    Ok(()) => continue,
                    Err(_) => json!({ "failed": text("name") }),
                }
            }
            "empty" => {
                shell.empty();
                json!({ "full": crate::shell::full() })
            }
            "start" => shell.start_with(),
            "pin" => json!({ "pin": { "id": text("id"), "name": text("name"), "exe": shell.exe(text("id")) } }),
            "notes" => {
                let all = apart(crate::ask::notes::read).join().ok().flatten();
                json!({ "notes": all.clone().unwrap_or_default(), "closed": all.is_none() })
            }
            "note-off" => {
                let id = v["id"].as_u64().map(|i| i as u32);
                apart(move || crate::ask::notes::drop(id));
                continue;
            }
            "apps" => json!({ "found": shell.apps(text("text")), "n": v["n"], "more": true }),
            "find" => json!({ "found": shell.find(text("text")), "n": v["n"] }),
            "admin" => {
                // Whoever says no to Windows meant it.
                let _ = crate::shell::admin(text("id"));
                continue;
            }
            "open" => match shell.start(text("id"), text("run"), text("exe"), text("file")) {
                Ok(()) => continue,
                Err(_) => json!({ "failed": text("name") }),
            },
            _ => match ask.answer(&v) {
                Some(a) => a,
                None => continue,
            },
        };
        if !tell(&answer) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_survive_as_text() {
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(unhex(&hex(&all)).unwrap(), all);
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
    }
}
