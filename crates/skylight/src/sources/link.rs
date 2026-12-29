//! The line to a plugin that comes with the island and stays on, such as the dock. It is
//! the private one between a program and whoever started it, so no other program
//! can listen or speak there. Both sides talk in lines of JSON.
//!
//! The island tells what is new and never waits for an answer: only the newest of
//! each thing is kept until the dock reads it.

use super::alert::{self, Alert};
use super::{post, Event};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, Read, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// A longer line is not read.
const LONG: u64 = 65536;
/// Clicks that wait for a dock that does not read. More are left out.
const WAITING: usize = 16;

/// What the dock wants.
#[derive(Debug, PartialEq)]
pub enum Ask {
    /// It is there, and knows nothing yet.
    Hello,
    /// Starts the focus timer, pauses it or goes on.
    Timer,
    /// Ends it.
    TimerStop,
    /// A button on the card of a plugin: the plugin, and the button.
    Click(String, String),
    /// One of its own cards on the island: `tasks`, `ai`, `clips` or `shelf`.
    Open(String),
    /// Someone looks at the headphones, so their levels should be new.
    Ears,
    /// Something to show for a moment.
    Alert(Alert),
    /// Its settings, as it was resized or switched there.
    Set(Map<String, Value>),
    /// What it shows on the island. Not for the dock, which is a window of its own.
    Card(Value),
    /// It did what was clicked on that card, or why it did not.
    Done(Option<String>),
    /// Its page in the settings.
    Settings,
    /// The user does not want it any more.
    Off,
}

impl Ask {
    fn parse(line: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(line).ok()?;
        let text = |what: &str| v[what].as_str().filter(|t| !t.is_empty() && t.len() <= 200 && !t.contains('\0')).map(String::from);
        Some(match v["ask"].as_str()? {
            "hello" => Self::Hello,
            "timer" => Self::Timer,
            "timer-stop" => Self::TimerStop,
            "click" => Self::Click(text("plugin")?, text("action")?),
            "open" => Self::Open(text("what")?),
            "ears" => Self::Ears,
            "alert" => Self::Alert(alert::parse(&v["alert"])?),
            "set" => Self::Set(v["is"].as_object()?.clone()),
            "card" if v["card"].is_object() => Self::Card(v["card"].clone()),
            "done" => Self::Done(v["trouble"].as_str().map(|t| super::plugins::plain(t, 160)).filter(|t| !t.is_empty())),
            "settings" => Self::Settings,
            "off" => Self::Off,
            _ => return None,
        })
    }
}

#[derive(Default)]
struct State {
    /// What was said last about each thing.
    last: BTreeMap<&'static str, Value>,
    /// Of those, what the dock did not hear yet.
    due: Vec<&'static str>,
    /// Said once, and in this order.
    once: VecDeque<Value>,
    over: bool,
}

/// One end of it. A dock that is started again gets a new one.
#[derive(Default)]
pub(super) struct Line {
    state: Mutex<State>,
    changed: Condvar,
}

impl Line {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Says it if it is new.
    pub fn tell(&self, about: &'static str, is: Value) {
        let mut state = self.lock();
        if state.last.get(about) == Some(&is) {
            return;
        }
        state.last.insert(about, is);
        if !state.due.contains(&about) {
            state.due.push(about);
        }
        self.changed.notify_all();
    }

    /// A button was used that belongs to the dock, or something on a card was set to this.
    pub fn click(&self, action: &str, to: Option<&Value>) {
        let mut state = self.lock();
        let line = to.map_or_else(|| json!({ "do": action }), |to| json!({ "do": action, "value": to }));
        // A slider that moves may say more than is read. Only its newest value counts.
        if let Some(last) = state.once.back_mut().filter(|last| to.is_some() && last["do"] == action) {
            *last = line;
        } else if state.once.len() < WAITING {
            state.once.push_back(line);
            self.changed.notify_all();
        }
    }

    /// Hangs up, on which the dock ends by itself.
    pub fn end(&self) {
        self.lock().over = true;
        self.changed.notify_all();
    }

    /// Writes what is new to the dock, until either hangs up.
    pub fn write(&self, mut to: impl Write) {
        loop {
            let lines: Vec<Value> = {
                let mut state = self.lock();
                while !state.over && state.due.is_empty() && state.once.is_empty() {
                    state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
                }
                if state.over {
                    return;
                }
                let due = std::mem::take(&mut state.due);
                let told = due.into_iter().map(|about| json!({ "tell": about, "is": state.last[about] })).collect::<Vec<_>>();
                told.into_iter().chain(state.once.drain(..)).collect()
            };
            // Not while it is locked, as the dock may be slow to read.
            for line in lines {
                if writeln!(to, "{line}").is_err() {
                    return;
                }
            }
            if to.flush().is_err() {
                return;
            }
        }
    }
}

/// Reads what the dock asks for, until it hangs up. What makes no sense is left out.
pub(super) fn read(mut from: impl BufRead, hear: impl Fn(Ask)) {
    let mut line = vec![];
    loop {
        line.clear();
        match from.by_ref().take(LONG).read_until(b'\n', &mut line) {
            Ok(1..) if line.ends_with(b"\n") => {}
            _ => return,
        }
        if let Some(ask) = Ask::parse(&line) {
            hear(ask);
        }
    }
}

static LINE: Mutex<Option<Arc<Line>>> = Mutex::new(None);

fn line() -> MutexGuard<'static, Option<Arc<Line>>> {
    LINE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The dock was started, and hears what the island tells from now on.
pub(super) fn open(new: &Arc<Line>) {
    *line() = Some(new.clone());
}

/// It ended. Another may have taken its place already.
pub(super) fn close(old: &Arc<Line>) {
    let mut now = line();
    if now.as_ref().is_some_and(|l| Arc::ptr_eq(l, old)) {
        *now = None;
    }
}

/// Whether there is a dock. Without one nothing has to be put together for it.
pub fn on() -> bool {
    line().is_some()
}

/// Tells the dock, if it is there and does not know yet.
pub fn tell(about: &'static str, is: Value) {
    if let Some(line) = line().as_ref() {
        line.tell(about, is);
    }
}

pub(super) fn heard(ask: Ask) {
    post(Event::Dock(ask));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;
    use std::sync::mpsc::{channel, Sender};
    use std::time::Duration;

    const SOON: Duration = Duration::from_secs(5);

    /// Passes on each line that was written.
    struct Lines(Sender<String>, Vec<u8>);

    impl Write for Lines {
        fn write(&mut self, all: &[u8]) -> std::io::Result<usize> {
            self.1.extend_from_slice(all);
            while let Some(end) = self.1.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.1.drain(..=end).collect();
                self.0.send(String::from_utf8(line).unwrap().trim().into()).map_err(|_| std::io::ErrorKind::BrokenPipe)?;
            }
            Ok(all.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn only_what_is_new_is_told() {
        let line = Arc::new(Line::default());
        // Before anybody reads, only the newest counts.
        for n in 0..100 {
            line.tell("timer", json!(n));
        }
        line.tell("theme", json!("glass"));
        line.click("undo", None);
        let (send, get) = channel();
        let writer = std::thread::spawn({
            let line = line.clone();
            move || line.write(Lines(send, vec![]))
        });
        let next = || get.recv_timeout(SOON).unwrap();
        assert_eq!([next(), next(), next()], [r#"{"tell":"timer","is":99}"#, r#"{"tell":"theme","is":"glass"}"#, r#"{"do":"undo"}"#]);
        line.tell("timer", json!(99));
        line.tell("timer", json!(100));
        assert_eq!(next(), r#"{"tell":"timer","is":100}"#);
        line.end();
        writer.join().unwrap();
        assert!(get.try_recv().is_err());
    }

    #[test]
    fn a_dock_that_does_not_read_holds_up_nothing() {
        let line = Line::default();
        for n in 0..1000 {
            line.click("undo", None);
            line.tell("timer", json!(n));
        }
        let state = line.lock();
        assert_eq!((state.once.len(), state.due.len()), (WAITING, 1));
    }

    #[test]
    fn odd_lines_are_left_out() {
        let text = "{\"ask\":\"hello\"}\nnonsense\n{\"ask\":\"format\"}\n{\"ask\":\"click\",\"plugin\":\"a\"}\n\
            {\"ask\":\"click\",\"plugin\":\"a\",\"action\":\"b\"}\n[]\n{\"ask\":\"set\",\"is\":{\"size\":40}}\n{\"ask\":\"open\"}\n{\"ask\":\"open\",\"what\":\"ai\"}\n{\"ask\":\"off\"}\n{\"ask\":\"hello\"}";
        let all = Mutex::new(vec![]);
        read(BufReader::new(text.as_bytes()), |a| all.lock().unwrap().push(a));
        let set = json!({ "size": 40 }).as_object().unwrap().clone();
        // The last line has no end, so it is only a part of one.
        assert_eq!(all.into_inner().unwrap(), [Ask::Hello, Ask::Click("a".into(), "b".into()), Ask::Set(set), Ask::Open("ai".into()), Ask::Off]);
    }

    #[test]
    fn a_line_without_end_is_not_read_for_ever() {
        let all = Mutex::new(0);
        read(BufReader::new(std::io::repeat(b'a')), |_| *all.lock().unwrap() += 1);
        assert_eq!(all.into_inner().unwrap(), 0);
    }
}
