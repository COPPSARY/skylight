//! To-do: what needs doing today. A task done once goes as soon as it is
//! ticked, a daily one stays ticked until the next day. A task can have a time,
//! when the island says that it is due. Beside the calendar it also shows the
//! tasks of a day picked there, and one for a later day is only under its day.

use super::calendar::turn;
use super::clock::{self, day};
use super::draft::{self, Draft, Key, FIELD};
use super::due::{Due, Repeat, Stamp};
use super::edit::{self, Edit, Press};
use super::parts::{icon, tinted, title, title_style};
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::config::Config;
use crate::i18n::{fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align, Style, Text};
use crate::shape::Shape;
use crate::sources::ai::now;
use crate::ui::{Canvas, Layer, Ui};
use std::{fs, io, path::{Path, PathBuf}};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::*;

const PAD: f32 = 22.0;
const HEAD: f32 = 42.0;
const ROW: f32 = 32.0;
/// Rows shown at once. The rest scroll.
const ROWS: usize = 5;
const GAP: f32 = 8.0;
const FOOT: f32 = 16.0;
const COMPACT: f32 = 204.0;
const CHECK_X: f32 = PAD + 10.0;
const TEXT_X: f32 = PAD + 30.0;
/// Half the room around a button that still counts.
const NEAR: f32 = 16.0;
/// The button that takes back the last task to go, after the title or further.
const UNDO: (f32, f32, f32, f32) = (PAD + 62.0, 12.0, 68.0, 24.0);
/// How thick the line through a finished task is.
const STRIKE: f32 = 1.8;
/// How long it takes to be drawn.
const STRUCK: u64 = 260;
const GREEN: (f32, f32, f32) = (0.19, 0.82, 0.35);
const BLUE: (f32, f32, f32) = (0.39, 0.7, 1.0);
const RED: (f32, f32, f32) = (1.0, 0.35, 0.3);
const ORANGE: (f32, f32, f32) = (1.0, 0.62, 0.04);
/// A card narrower than this has the time of a task under its name, and the
/// buttons closer together.
const NARROW: f32 = 400.0;
/// The time beside a task.
const WHEN: Style = style(11.5, 560.0, Align::Right);
/// And under it.
const UNDER: Style = style(10.5, 560.0, Align::Left);
/// "Later" says it again after this many minutes.
const LATER: i64 = 10;
/// Longest task, in characters.
const MOST: usize = 200;

#[derive(Clone, Debug, PartialEq)]
struct Task {
    /// Tells it from the others while the app runs.
    id: u32,
    text: String,
    done: bool,
    /// Without a time, once or every day.
    repeat: Repeat,
    due: Option<Due>,
    /// The day it is for, when it has one but no time.
    date: Option<i64>,
}

impl Task {
    /// The day it is for: that of its time, or the one it was given.
    fn for_day(&self) -> Option<i64> {
        self.due.map(|due| due.at.day()).or(self.date)
    }
}

/// A task that is due now.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub id: u32,
    pub text: String,
    pub at: Stamp,
}

/// The tasks without any drawing.
#[derive(Debug, Default, PartialEq)]
struct List {
    /// The day the ticks belong to.
    day: String,
    tasks: Vec<Task>,
    /// The next task gets this.
    id: u32,
}

impl List {
    fn parse(file: &str) -> Self {
        let mut list = Self::default();
        for line in file.lines() {
            if let Some(day) = line.strip_prefix("day = ") {
                list.day = day.trim().into();
                continue;
            }
            // The day and the time of the task above. On lines of their own,
            // so that a version without them still finds its tasks.
            if let Some(date) = line.strip_prefix("on = ") {
                if let Some(task) = list.tasks.last_mut() {
                    task.date = first_minute(date.trim()).map(Stamp::day);
                }
                continue;
            }
            if let Some(due) = line.strip_prefix("due = ") {
                if let Some(task) = list.tasks.last_mut() {
                    read_due(task, due);
                }
                continue;
            }
            if let Some(again) = line.strip_prefix("later = ") {
                if let Some(due) = list.tasks.last_mut().and_then(|t| t.due.as_mut()) {
                    due.again = Stamp::read(again);
                }
                continue;
            }
            let done = line.starts_with("[x] ");
            let Some(rest) = line.strip_prefix("[ ] ").or(line.strip_prefix("[x] ")) else { continue };
            let Some((kind @ ("once" | "daily"), text)) = rest.split_once(' ') else { continue };
            let text = text.trim();
            if !text.is_empty() {
                let repeat = if kind == "daily" { Repeat::Daily } else { Repeat::Once };
                list.push(text.into(), done, repeat);
            }
        }
        list
    }

    fn write(&self) -> String {
        let mut out = format!("day = {}\n", self.day);
        for t in &self.tasks {
            let mark = if t.done { 'x' } else { ' ' };
            let kind = if t.repeat == Repeat::Once { "once " } else { "daily" };
            out += &format!("[{mark}] {kind} {}\n", t.text);
            if let Some(date) = t.date {
                let midnight = Stamp(0).on_day(date).text();
                out += &format!("on = {}\n", midnight.trim_end_matches(" 00:00"));
            }
            if let Some(due) = &t.due {
                let told = if due.told { " told" } else { "" };
                out += &format!("due = {} {}{told}\n", due.at.text(), t.repeat.word());
                if let Some(again) = due.again {
                    out += &format!("later = {}\n", again.text());
                }
            }
        }
        out
    }

    fn push(&mut self, text: String, done: bool, repeat: Repeat) {
        self.tasks.push(Task { id: self.id, text, done, repeat, due: None, date: None });
        self.id += 1;
    }

    /// The places of the tasks on show: all of them, or those that give
    /// another day its dot.
    fn on(&self, day: Option<i64>) -> Vec<usize> {
        let there = |t: &Task| day.is_none_or(|day| t.for_day().is_some_and(|first| t.repeat.falls(first, day)));
        self.tasks.iter().enumerate().filter(|(_, t)| there(t)).map(|(at, _)| at).collect()
    }

    /// All but those of later days, which the calendar beside it has.
    fn today(&self) -> Vec<usize> {
        self.tasks.iter().enumerate().filter(|(_, t)| !self.waits(t)).map(|(at, _)| at).collect()
    }

    fn find(&self, id: u32) -> Option<usize> {
        self.tasks.iter().position(|t| t.id == id)
    }

    /// Takes a new task, on one line. False when there is nothing in it.
    fn add(&mut self, text: &str) -> bool {
        let text: String = text.replace('\n', " ").trim().chars().take(MOST).collect();
        if text.is_empty() {
            return false;
        }
        self.push(text, false, Repeat::Once);
        true
    }

    /// The same for another day, which has no time until it is given one.
    fn add_on(&mut self, text: &str, day: Option<i64>) -> bool {
        let added = self.add(text);
        if let (true, Some(task)) = (added, self.tasks.last_mut()) {
            task.date = day;
        }
        added
    }

    /// A daily task is ticked or unticked. Any other is finished with, and goes.
    fn tick(&mut self, at: usize) {
        match self.tasks.get_mut(at) {
            Some(t) if t.repeat != Repeat::Once => t.done ^= true,
            Some(_) => self.remove(at),
            None => {}
        }
    }

    fn repeat(&mut self, at: usize, now: Stamp) {
        let Some(t) = self.tasks.get_mut(at) else { return };
        t.repeat = if t.repeat == Repeat::Once { Repeat::Daily } else { Repeat::Once };
        // One that is over begins with its next time.
        if let Some(due) = t.due.as_mut().filter(|d| t.repeat != Repeat::Once && d.at <= now) {
            *due = Due::new(t.repeat.settle(due.at, now));
        }
    }

    /// Gives a task a time, or takes it away.
    fn set(&mut self, id: u32, time: Option<(Stamp, Repeat)>) {
        let today = first_minute(&self.day).map(Stamp::day);
        let Some(t) = self.find(id).map(|at| &mut self.tasks[at]) else { return };
        // Without its time it stays on a day still to come.
        let later = t.for_day().filter(|day| time.is_none() && t.repeat == Repeat::Once && today.is_some_and(|today| *day > today));
        t.due = time.map(|(at, _)| Due::new(at));
        t.date = later;
        t.repeat = match time {
            Some((_, repeat)) => repeat,
            // Without a time there is only every day.
            None if t.repeat != Repeat::Once => Repeat::Daily,
            None => Repeat::Once,
        };
        // One that was ticked is to be done again at its new time.
        if time.is_some() || t.repeat == Repeat::Once {
            t.done = false;
        }
    }

    /// When the first of them is due.
    fn next(&self) -> Option<Stamp> {
        self.tasks.iter().filter(|t| !t.done).filter_map(|t| t.due.as_ref()?.next()).min()
    }

    /// Those that are due now, each told once.
    fn ring(&mut self, now: Stamp) -> Vec<Told> {
        let mut all = vec![];
        for t in self.tasks.iter_mut().filter(|t| !t.done) {
            let Some(due) = &mut t.due else { continue };
            // It moves on when its day is over.
            let first = due.at;
            if due.ring(t.repeat, now) {
                let at = if due.told { due.at } else { first };
                all.push(Told { id: t.id, text: t.text.clone(), at });
            }
        }
        all
    }

    fn remove(&mut self, at: usize) {
        if at < self.tasks.len() {
            self.tasks.remove(at);
        }
    }

    /// Puts back a task that went, as near to where it was as there is.
    fn restore(&mut self, at: usize, task: Task) {
        self.tasks.insert(at.min(self.tasks.len()), task);
    }

    /// Starts `today`, if it is not the day of the ticks. True when it did.
    fn roll(&mut self, today: &str) -> bool {
        if today.is_empty() || self.day == today {
            return false;
        }
        // Without a day there is no telling when the ticks were made.
        if !self.day.is_empty() {
            self.tasks.retain(|t| t.repeat != Repeat::Once || !t.done);
            let day = first_minute(today);
            for t in &mut self.tasks {
                if let (Some(due), Some(day)) = (&mut t.due, day) {
                    due.roll(t.repeat, t.done, day.day());
                }
                t.done = false;
            }
        }
        self.day = today.into();
        true
    }

    /// Whether a task is for another day than the one of the list.
    fn waits(&self, t: &Task) -> bool {
        let today = first_minute(&self.day).map(Stamp::day);
        let later = t.for_day().zip(today).is_some_and(|(day, today)| day > today);
        later && t.due.is_none_or(|due| due.again.is_none())
    }

    fn left(&self) -> usize {
        self.tasks.iter().filter(|t| !t.done && !self.waits(t)).count()
    }
}

/// The midnight a day such as 2026-12-31 begins with.
fn first_minute(day: &str) -> Option<Stamp> {
    Stamp::read(&format!("{day} 00:00"))
}

/// Reads such as `2026-12-31 09:05 weekly told`. Anything odd leaves the task
/// without a time.
fn read_due(task: &mut Task, line: &str) {
    let mut words = line.split_whitespace();
    let (Some(date), Some(time)) = (words.next(), words.next()) else { return };
    let Some(at) = Stamp::read(&format!("{date} {time}")) else { return };
    let mut due = Due::new(at);
    for word in words {
        due.told |= word == "told";
        task.repeat = Repeat::read(word).unwrap_or(task.repeat);
    }
    task.due = Some(due);
}

/// What the island writes beside a task: the time, and the day if it is another.
pub fn label(at: Stamp, now: Stamp) -> String {
    let unix = at.unix();
    let time = clock::moment(unix, unix);
    match at.day() - now.day() {
        0 => time,
        1 => format!("{} {time}", tr("Tomorrow")),
        // As if it was long until then, which adds the weekday.
        2..=6 => clock::moment(unix, 0),
        _ => edit::month_day(at),
    }
}

/// Where the list is kept. None when a file is there that cannot be read, so
/// it is never written over.
fn load(path: PathBuf) -> (List, Option<PathBuf>) {
    match fs::read(&path) {
        Ok(bytes) => (List::parse(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}')), Some(path)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (List::default(), Some(path)),
        Err(_) => (List::default(), None),
    }
}

fn save(path: &Path, list: &List) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("txt.new");
    fs::write(&new, list.write())?;
    fs::rename(new, path)
}

/// How far down the list can be scrolled.
fn end(tasks: usize) -> f32 {
    tasks.saturating_sub(ROWS) as f32 * ROW
}

fn rows(tasks: usize) -> usize {
    // An empty list still says that it is.
    tasks.clamp(1, ROWS)
}

/// Top of the text field.
fn field(tasks: usize) -> f32 {
    HEAD + rows(tasks) as f32 * ROW + GAP
}

fn tall(tasks: usize) -> f32 {
    field(tasks) + FIELD + FOOT
}

/// Where the task at `at` is once the one at `went` has gone, unless it is that one.
fn moved_up(at: usize, went: Option<usize>) -> Option<usize> {
    match went {
        Some(w) if w == at => None,
        Some(w) if w < at => Some(at - 1),
        _ => Some(at),
    }
}

/// Where the cross is on a card this wide.
fn cross_x(width: f32) -> f32 {
    width - PAD - 10.0
}

/// From one button of a task to the next.
fn apart(width: f32) -> f32 {
    if width < NARROW { 28.0 } else { 34.0 }
}

/// And the button left of it, for a daily task.
fn repeat_x(width: f32) -> f32 {
    cross_x(width) - apart(width)
}

/// And the one for the time, left of that.
fn bell_x(width: f32) -> f32 {
    repeat_x(width) - apart(width)
}

/// Room for the text of a task, and for the time after it.
fn rooms(text: &Text, when: &str, width: f32) -> Result<(f32, f32)> {
    let all = bell_x(width) - NEAR - TEXT_X;
    let time = if when.is_empty() || width < NARROW { 0.0 } else { text.width(when, WHEN)?.ceil() + 4.0 };
    Ok((if time > 0.0 { all - time - 8.0 } else { all }, time))
}

pub struct Todo {
    /// Width of the open card, and where on the canvas it starts.
    wide_card: f32,
    at: f32,
    /// It is beside the calendar, and the day picked there when not today.
    joined: bool,
    day: Option<i64>,
    /// Where the button that takes back is.
    undo_at: (f32, f32, f32, f32),
    list: List,
    path: Option<PathBuf>,
    draft: Draft,
    typing: bool,
    /// How far the list is scrolled.
    from: f32,
    form: Form,
    card: Layer,
    /// The card is only ever opened, so this stays empty.
    bubble: Layer,
    bead: Bead,
    undo: Bead,
    /// The task being crossed out, which goes when that is done.
    going: Option<usize>,
    /// The last task to go, and where it was.
    gone: Option<(usize, Task)>,
    /// The page for the time of a task, while it is open.
    edit: Option<Edit>,
    /// Scrolled on that page, but short of a step.
    rest: f32,
    /// The Unix second when the next task is due.
    next: Option<i64>,
    /// Grows from nothing to the width of the task, with the line in it.
    strike: ContainerVisual,
    line: Layer,
}

impl Todo {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let (list, path) = load(Config::path().with_file_name("todo.txt"));
        let card = ui.layer((W, tall(0)), |_| Ok(()))?;
        let mut me = Self {
            wide_card: W,
            at: left(W),
            joined: false,
            day: None,
            undo_at: UNDO,
            list,
            path,
            draft: Draft::default(),
            typing: false,
            from: 0.0,
            form: Form::Hidden,
            undo: Bead::button(ui, &card.visual.cast()?, false)?,
            card,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            bead: Bead::new(ui, &main.content)?,
            going: None,
            gone: None,
            edit: None,
            rest: 0.0,
            next: None,
            strike: ui.c.CreateContainerVisual()?,
            line: ui.layer((1.0, STRIKE), |_| Ok(()))?,
        };
        me.card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&me.card.visual)?;
        me.strike.SetOpacity(0.0)?;
        me.strike.Children()?.InsertAtTop(&me.line.visual)?;
        main.content.Children()?.InsertAtTop(&me.strike.cast::<Visual>()?)?;
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        me.roll(ui)?;
        me.renew();
        Ok(me)
    }

    /// Looks again when the next task is due, as the clock or its zone may have
    /// been changed.
    pub fn renew(&mut self) {
        self.next = self.list.next().map(Stamp::unix);
    }

    /// The Unix second when the next task is due.
    pub fn next(&self) -> Option<i64> {
        self.next
    }

    /// The days that have a task, and how each comes back.
    pub fn marks(&self) -> Vec<(i64, Repeat)> {
        self.list.tasks.iter().filter_map(|t| Some((t.for_day()?, t.repeat))).collect()
    }

    /// The tasks that are due now. Each is given out once.
    pub fn ring(&mut self, ui: &Ui) -> Result<Vec<Told>> {
        let told = self.list.ring(Stamp::at(now()));
        if !told.is_empty() {
            self.save();
            self.draw(ui)?;
        }
        Ok(told)
    }

    /// "Done" or "Later" on a task that was due.
    pub fn answer(&mut self, ui: &Ui, id: u32, done: bool) -> Result<()> {
        // One being crossed out would leave the places wrong.
        self.finish(ui)?;
        let Some(at) = self.list.find(id) else { return Ok(()) };
        // Its page would show the time from before.
        self.edit = self.edit.take().filter(|e| e.id != id);
        let task = &mut self.list.tasks[at];
        if !done {
            if let Some(due) = &mut task.due {
                due.again = Some(Stamp(Stamp::at(now()).0 + LATER));
            }
        } else if task.repeat != Repeat::Once {
            task.done = true;
        } else {
            self.gone = Some((at, task.clone()));
            self.list.remove(at);
        }
        self.clamp();
        self.save();
        self.draw(ui)
    }

    /// Puts it beside the calendar, or back on a card of its own.
    pub fn join(&mut self, ui: &Ui, on: bool) -> Result<()> {
        // A page for a time that was open is not carried over.
        (self.joined, self.day, self.edit, self.from) = (on, None, None, 0.0);
        self.clamp();
        self.draw(ui)
    }

    /// Shows the tasks of the day picked on the calendar, or all of them again.
    pub fn look_at(&mut self, ui: &Ui, day: Option<i64>) -> Result<()> {
        if day == self.day {
            return Ok(());
        }
        // One being crossed out is finished with where it was.
        self.finish(ui)?;
        (self.day, self.from, self.edit) = (day, 0.0, None);
        self.typing &= !self.past();
        self.draw(ui)
    }

    /// Whether the day on show is over, so nothing can be added to it.
    fn past(&self) -> bool {
        self.day.zip(first_minute(&self.list.day)).is_some_and(|(day, today)| day < today.day())
    }

    /// The places of the tasks on show.
    fn shown(&self) -> Vec<usize> {
        match self.day {
            None if self.joined => self.list.today(),
            day => self.list.on(day),
        }
    }

    /// How many tasks are on show.
    fn count(&self) -> usize {
        self.shown().len()
    }

    /// There may be less to scroll now.
    fn clamp(&mut self) {
        self.from = self.from.min(end(self.count()));
    }

    /// How high the open card is. Beside the month it stays as it is, whatever
    /// day is picked.
    fn tall(&self) -> f32 {
        match &self.edit {
            _ if self.joined => tall(ROWS),
            Some(_) => edit::TALL,
            None => tall(self.count()),
        }
    }

    /// Top of the text field. Beside the month it keeps to the bottom.
    fn field_top(&self) -> f32 {
        if self.joined { tall(ROWS) - FOOT - FIELD } else { field(self.count()) }
    }

    fn save(&mut self) {
        self.renew();
        if let Some(path) = &self.path {
            // It is still on the island, and the next change tries again.
            let _ = save(path, &self.list);
        }
    }

    /// Looks whether a new day has begun. True when the card changed.
    pub fn roll(&mut self, ui: &Ui) -> Result<bool> {
        if !self.list.roll(&day(now())) {
            return Ok(false);
        }
        // Yesterday's task is not brought back.
        (self.going, self.gone, self.edit, self.day) = (None, None, None, None);
        self.strike.SetOpacity(0.0)?;
        // Nothing to keep for someone who never added a task.
        if !self.list.tasks.is_empty() {
            self.save();
        }
        self.clamp();
        self.draw(ui)?;
        Ok(true)
    }

    /// Tasks still to be done.
    pub fn left(&self) -> usize {
        self.list.left()
    }

    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn stop_typing(&mut self, ui: &Ui) -> Result<()> {
        self.typing = false;
        self.draw(ui)
    }

    /// Takes a typed key. True when the clipboard is wanted.
    pub fn key(&mut self, ui: &Ui, unit: u16) -> Result<bool> {
        if !self.typing {
            return Ok(false);
        }
        match self.draft.key(unit) {
            Key::Paste => return Ok(true),
            Key::Changed => self.draw(ui)?,
            Key::Send => self.add(ui)?,
            Key::Leave => self.stop_typing(ui)?,
            Key::Nothing => {}
        }
        Ok(false)
    }

    pub fn paste(&mut self, ui: &Ui, text: &str) -> Result<()> {
        if self.typing && self.draft.put(text) == Key::Changed {
            self.draw(ui)?;
        }
        Ok(())
    }

    /// Adds what was written, and shows it at the end of the list.
    fn add(&mut self, ui: &Ui) -> Result<()> {
        if self.list.add_on(&self.draft.take(), self.day) {
            self.from = end(self.count());
            self.save();
        }
        self.draw(ui)
    }

    /// Whether a task is being crossed out, to be finished with shortly.
    pub fn striking(&self) -> bool {
        self.going.is_some()
    }

    /// Takes away the task that was crossed out. True when there was one.
    pub fn finish(&mut self, ui: &Ui) -> Result<bool> {
        let Some(at) = self.going.take() else { return Ok(false) };
        self.strike.SetOpacity(0.0)?;
        self.gone = self.list.tasks.get(at).cloned().map(|task| (at, task));
        self.list.tick(at);
        self.clamp();
        self.save();
        self.draw(ui)?;
        Ok(true)
    }

    /// Starts the line through the task at `at`.
    fn cross_out(&mut self, ui: &Ui, at: usize) -> Result<()> {
        self.going = Some(at);
        let Some(task) = self.list.tasks.get(at) else { return Ok(()) };
        let when = when(task, Stamp::at(now()), self.day);
        let room = rooms(&ui.text, &when, self.wide_card)?.0;
        let wide = ui.text.width(&task.text, style(13.5, 520.0, Align::Left))?.min(room);
        self.line.resize(ui, (wide, STRIKE))?;
        self.line.redraw(ui, |c| {
            c.pill((0.0, 0.0, wide, STRIKE), &c.white(0.85)?);
            Ok(())
        })?;
        self.line.look(ui, 1.0, 0.0, 1.0, 1)?;
        self.strike.SetScale(Vector3 { x: 0.0, y: 1.0, z: 1.0 })?;
        ui.ease(&self.strike, "Scale.X", 1.0, STRUCK)
    }

    /// Keeps the line on its task, also when the list is scrolled.
    fn place_strike(&self, ui: &Ui) -> Result<()> {
        let first = (self.from / ROW).round() as usize;
        let shown = self.shown();
        let row = self.going.and_then(|at| shown.iter().position(|i| *i == at));
        let row = row.filter(|row| (first..first + ROWS).contains(row)).map(|row| row - first);
        if let Some(row) = row {
            let y = HEAD + (row as f32 + 0.5) * ROW - STRIKE / 2.0;
            self.strike.SetOffset(ui.v3((self.at + TEXT_X, y)))?;
        }
        self.strike.SetOpacity(if row.is_some() && self.form == Form::Expanded && self.edit.is_none() { 1.0 } else { 0.0 })
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        self.place_strike(ui)?;
        if self.form != Form::Expanded {
            return Ok(());
        }
        let width = self.wide_card;
        self.card.resize(ui, (width, self.tall()))?;
        if let Some(edit) = &self.edit {
            self.undo.hide()?;
            return self.card.redraw(ui, |c| edit.draw(c, width, Stamp::at(now())));
        }
        let shown = self.shown();
        let count = shown.len();
        let (list, draft, typing, day) = (&self.list, &self.draft, self.typing, self.day);
        let (top, past) = (self.field_top(), self.past());
        let first = (self.from / ROW).round() as usize;
        let going = self.going;
        // Asked for only when there is something to compare it with.
        let clock = (day.is_some() || list.tasks.iter().any(|t| t.for_day().is_some())).then(|| Stamp::at(now()));
        let heading = match day.zip(clock) {
            Some((day, now)) => edit::day_name(Stamp(0).on_day(day), now),
            None => tr("To-do").into(),
        };
        if self.gone.is_some() {
            let after = ui.text.width(&heading, title_style())?.ceil() + 10.0;
            self.undo_at.0 = UNDO.0.max(PAD + after);
            self.undo.write(ui, self.at, self.undo_at, |c| {
                icon(c, &icons::UNDO, (16.0, UNDO.3 / 2.0), 14.0, 0.85)?;
                c.text.draw(c.dc, tr("Undo"), style(12.0, 600.0, Align::Left), (28.0, 3.0, UNDO.2 - 28.0, 18.0), &c.white(0.85)?)
            })?;
        } else {
            self.undo.hide()?;
        }
        self.card.redraw(ui, |c| {
            title(c, &heading, (PAD, 14.0, 200.0, 20.0))?;
            let left = match day {
                None => list.left(),
                // A task that comes back has no tick for another day.
                Some(_) => shown.iter().filter(|at| !list.tasks[**at].done || list.tasks[**at].repeat != Repeat::Once).count(),
            };
            let note = match left {
                0 if count > 0 => tr("All done").into(),
                0 => String::new(),
                n => fill(tr("{n} left"), &[("n", &n)]),
            };
            c.text.draw(c.dc, &note, style(12.5, 560.0, Align::Right), (width - PAD - 120.0, 14.0, 120.0, 20.0), &c.white(0.55)?)?;
            for (row, &i) in shown.iter().skip(first).take(ROWS).enumerate() {
                let task = &list.tasks[i];
                let y = HEAD + (row as f32 + 0.5) * ROW;
                if day.is_some() && task.repeat != Repeat::Once {
                    // Its tick is for today.
                    draw_task(c, &Task { done: false, ..task.clone() }, true, clock, day, width, y)?;
                } else if going == Some(i) {
                    // It shows as ticked while the line is drawn through it.
                    draw_task(c, &Task { done: true, ..task.clone() }, false, clock, day, width, y)?;
                } else {
                    draw_task(c, task, day.is_none() && list.waits(task), clock, day, width, y)?;
                }
            }
            if count == 0 {
                let area = (PAD, HEAD, width - PAD * 2.0, ROW);
                let none = if day.is_none() { tr("Nothing for today") } else { tr("Nothing on this day") };
                c.text.draw(c.dc, none, style(13.5, 500.0, Align::Left), area, &c.white(0.45)?)?;
            }
            if past {
                return Ok(());
            }
            draft::draw(c, draft, typing, tr("Add a task"), !draft.empty(), (PAD, top, width - PAD * 2.0))
        })
    }

    /// A press on the page for the time.
    fn pressed_edit(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let (width, clock) = (self.wide_card, Stamp::at(now()));
        let Some(edit) = &mut self.edit else { return Ok(false) };
        let Some(press) = edit.press((x, y), width, clock) else { return Ok(false) };
        let id = edit.id;
        match press {
            Press::Step { at, line, on } => {
                self.bead.press(ui, (self.at + at.0, at.1), NEAR)?;
                edit.step(line, on, clock);
                return self.draw(ui).map(|_| true);
            }
            Press::Save(at, repeat) => self.list.set(id, Some((at, repeat))),
            Press::Remove => self.list.set(id, None),
            Press::Back => {}
        }
        self.edit = None;
        // It may have left the day on show.
        self.clamp();
        self.save();
        self.draw(ui)?;
        Ok(true)
    }

    fn pressed(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        if self.edit.is_some() {
            return self.pressed_edit(ui, x, y);
        }
        // What was on screen when it was pressed, before a task goes.
        let (shown, from, went, top) = (self.shown(), self.from, self.going, self.field_top());
        let count = shown.len();
        if let Some(at) = went {
            // Its tick pressed again keeps the task. Anything else is done
            // after the task has gone.
            let row = shown.iter().position(|i| *i == at).map(|row| row as f32 - (self.from / ROW).round());
            if (x - CHECK_X).abs() <= NEAR && row == Some(((y - HEAD) / ROW).floor()) {
                self.going = None;
                self.draw(ui)?;
                return Ok(true);
            }
            self.finish(ui)?;
        }
        let (left_of, top_of, wide, high) = self.undo_at;
        if (left_of..left_of + wide).contains(&x) && (top_of..top_of + high).contains(&y) {
            if let Some((at, task)) = self.gone.take() {
                self.list.restore(at, task);
                self.save();
                self.draw(ui)?;
                return Ok(true);
            }
        }
        if !self.past() && (top..top + FIELD).contains(&y) && (PAD..self.wide_card - PAD).contains(&x) {
            if draft::on_button(x, (PAD, self.wide_card - PAD * 2.0)) && !self.draft.empty() {
                self.add(ui)?;
            } else {
                self.typing = true;
                self.draw(ui)?;
            }
            return Ok(true);
        }
        let row = ((y - HEAD) / ROW).floor();
        if row < 0.0 || row >= rows(count) as f32 {
            return Ok(false);
        }
        let at = (from / ROW).round() as usize + row as usize;
        if at >= count {
            return Ok(false);
        }
        // The task that went has nothing left to press.
        let Some(at) = moved_up(shown[at], went) else { return Ok(true) };
        let (bell, repeat, cross) = (bell_x(self.wide_card), repeat_x(self.wide_card), cross_x(self.wide_card));
        // Close together, the nearest one is meant.
        let near = [CHECK_X, bell, repeat, cross].into_iter().filter(|b| (x - b).abs() <= NEAR);
        let Some(button) = near.min_by(|a, b| (x - a).abs().total_cmp(&(x - b).abs())) else {
            return Ok(false);
        };
        // The tick of a task that comes back is for today only.
        if button == CHECK_X && self.day.is_some() && self.list.tasks[at].repeat != Repeat::Once {
            return Ok(false);
        }
        self.bead.press(ui, (self.at + button, HEAD + (row + 0.5) * ROW), NEAR)?;
        if button == CHECK_X && self.list.tasks[at].repeat == Repeat::Once {
            self.cross_out(ui, at)?;
        } else if button == CHECK_X {
            self.list.tick(at);
        } else if button == bell {
            let (task, clock) = (&self.list.tasks[at], Stamp::at(now()));
            let time = task.due.as_ref().map(|d| d.at);
            self.edit = Some(Edit::new(task.id, &task.text, time, task.repeat, clock).start_on(task.date, clock));
            (self.typing, self.rest) = (false, 0.0);
            self.draw(ui)?;
            return Ok(true);
        } else if button == repeat {
            self.list.repeat(at, Stamp::at(now()));
        } else {
            self.gone = Some((at, self.list.tasks[at].clone()));
            self.list.remove(at);
        }
        self.clamp();
        self.save();
        self.draw(ui)?;
        Ok(true)
    }
}

/// The time beside a task, or its day if it has no time and that is not today.
/// On a day picked on the calendar, only the time of it.
fn when(task: &Task, now: Stamp, day: Option<i64>) -> String {
    let Some(due) = &task.due else {
        // One that comes back is past its first day for good.
        let other = |date: &i64| day.is_none() && *date != now.day() && (task.repeat == Repeat::Once || *date > now.day());
        return task.date.filter(other).map_or(String::new(), |date| edit::day_name(Stamp(0).on_day(date), now));
    };
    match day {
        Some(day) => label(due.at.on_day(day), due.at.on_day(day)),
        None => label(due.again.unwrap_or(due.at), now),
    }
}

/// `waits` is for one of another day, `clock` the time now, `day` the one picked.
fn draw_task(c: &Canvas, task: &Task, waits: bool, clock: Option<Stamp>, day: Option<i64>, width: f32, y: f32) -> Result<()> {
    let (bell, repeat, cross) = (bell_x(width), repeat_x(width), cross_x(width));
    if crate::theme::cute() {
        // The Ribbon theme's hearts: an outline, then a full one with its tick.
        let colour = crate::theme::accent((1.0, 1.0, 1.0));
        if task.done {
            tinted(c, &icons::HEART, (CHECK_X, y), 22.0, colour, 1.0)?;
            tinted(c, &icons::CHECK, (CHECK_X, y - 0.5), 10.0, (1.0, 1.0, 1.0), 1.0)?;
        } else {
            tinted(c, &icons::HEART_LINE, (CHECK_X, y), 19.0, colour, 0.85)?;
        }
    } else if crate::theme::angel() {
        crate::angel::mark(c, (CHECK_X, y), task.done, crate::theme::line())?;
    } else if task.done {
        c.disc((CHECK_X, y), 9.0, &c.color(GREEN, 1.0)?);
        tinted(c, &icons::CHECK, (CHECK_X, y), 14.0, (1.0, 1.0, 1.0), 1.0)?;
    } else {
        c.arc((CHECK_X, y), 8.2, 1.6, 1.0, &c.white(0.45)?)?;
    }
    let when = clock.map_or(String::new(), |now| when(task, now, day));
    let (room, time) = rooms(c.text, &when, width)?;
    // Narrow, a time goes under the name, which moves up to make room.
    let under = width < NARROW && !when.is_empty();
    let area = (TEXT_X, y - if under { 15.0 } else { 10.0 }, room, 20.0);
    let ink = c.white(match (task.done, waits) { (true, _) => 0.4, (_, true) => 0.6, _ => 0.95 })?;
    c.text.draw(c.dc, &task.text, style(13.5, 520.0, Align::Left), area, &ink)?;
    if let Some(now) = clock.filter(|_| !when.is_empty()) {
        // One that comes back is not late on another day.
        let counts = day.is_none() || task.repeat == Repeat::Once;
        let over = match &task.due {
            Some(due) => due.next().is_none_or(|at| at <= now),
            None => task.date.is_some_and(|date| date < now.day()),
        };
        let late = !task.done && counts && over;
        let ink = if late { c.color(RED, 1.0)? } else { c.white(0.5)? };
        if under {
            c.text.draw(c.dc, &when, UNDER, (TEXT_X, y + 1.0, room, 14.0), &ink)?;
        } else {
            c.text.draw(c.dc, &when, WHEN, (TEXT_X + room + 8.0, y - 9.0, time, 18.0), &ink)?;
        }
    }
    let (tint, alpha) = if task.due.is_some() { (ORANGE, 1.0) } else { (crate::theme::ink(), 0.25) };
    tinted(c, &icons::BELL, (bell, y), 17.0, tint, alpha)?;
    let (tint, alpha) = if task.repeat != Repeat::Once { (BLUE, 1.0) } else { (crate::theme::ink(), 0.25) };
    tinted(c, &icons::REPEAT, (repeat, y), 17.0, tint, alpha)?;
    icon(c, &icons::CROSS, (cross, y), 15.0, 0.4)
}

impl Activity for Todo {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, self.tall()) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        self.form = form;
        self.typing &= form == Form::Expanded;
        if form != Form::Expanded && self.day.is_some() {
            (self.day, self.edit) = (None, None);
            self.clamp();
        }
        self.draw(ui)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if (self.at, self.wide_card) == (col.from, col.width) {
            return Ok(());
        }
        (self.at, self.wide_card) = (col.from, col.width);
        self.card.resize(ui, (col.width, self.tall()))?;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        Some(&self.bead)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        // Everywhere but on a button it can be dragged.
        if what == Pointer::Down { self.pressed(ui, x, y) } else { Ok(false) }
    }

    fn scrolls_at(&self, _: f32, y: f32) -> bool {
        // Said right before `scroll`, which is not told where.
        self.edit.as_ref().is_none_or(|e| e.look(y))
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        if let Some(edit) = &mut self.edit {
            // Up is later, as on other wheels of numbers.
            let steps = turn(&mut self.rest, -by);
            if steps != 0 {
                edit.scroll(steps, Stamp::at(now()));
                self.draw(ui)?;
            }
            return Ok(true);
        }
        let to = (self.from + by).clamp(0.0, end(self.count()));
        if to == self.from {
            return Ok(false);
        }
        self.from = to;
        self.draw(ui)?;
        Ok(true)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_that_went_comes_back_where_it_was() {
        let mut l = list();
        let task = l.tasks[0].clone();
        l.tick(0);
        l.restore(0, task.clone());
        assert_eq!(l, list());
        l.tasks.clear();
        l.restore(5, task.clone());
        assert_eq!(l.tasks, [task]);
    }

    #[test]
    fn a_press_stays_on_its_task_when_one_above_goes() {
        let mut l = list();
        let pressed = l.tasks[2].clone();
        l.remove(0);
        assert_eq!(moved_up(2, Some(0)).map(|at| &l.tasks[at]), Some(&pressed));
        assert_eq!((moved_up(0, Some(1)), moved_up(1, Some(1)), moved_up(1, None)), (Some(0), None, Some(1)));
    }

    fn list() -> List {
        List::parse("day = 2026-12-23\n[ ] once  Send the report\n[x] once  Call the bank\n[x] daily Stretch\n")
    }

    fn texts(l: &List) -> Vec<(&str, bool, bool)> {
        l.tasks.iter().map(|t| (t.text.as_str(), t.done, t.repeat != Repeat::Once)).collect()
    }

    #[test]
    fn the_file_reads_back_as_written() {
        let mut l = list();
        assert_eq!(texts(&l), [("Send the report", false, false), ("Call the bank", true, false), ("Stretch", true, true)]);
        assert!(l.add("  two\nlines [x] daily  "));
        assert_eq!(List::parse(&l.write()), l);
        let junk = "hello\n[ ] \n[ ] weekly thing\n[ ] once \n[y] once no\n";
        assert_eq!(List::parse(junk), List::default());
    }

    #[test]
    fn a_new_day_clears_what_was_done_and_brings_back_daily_tasks() {
        let mut l = list();
        assert!(!l.roll("2026-12-23"));
        assert_eq!(l.left(), 1);
        assert!(l.roll("2026-12-24"));
        assert_eq!(texts(&l), [("Send the report", false, false), ("Stretch", false, true)]);
        // Ticks of an unknown day are left alone, and so is an unknown today.
        let mut l = List::parse("[x] once  Call the bank");
        assert!(l.roll("2026-12-24") && !l.roll(""));
        assert_eq!(texts(&l), [("Call the bank", true, false)]);
    }

    #[test]
    fn buttons_change_only_their_task() {
        let mut l = list();
        l.repeat(0, Stamp(0));
        l.tick(0);
        l.remove(1);
        l.remove(9);
        l.tick(9);
        assert_eq!(texts(&l), [("Send the report", true, true), ("Stretch", true, true)]);
        // Unticked again, as it is daily.
        l.tick(1);
        assert_eq!(texts(&l)[1], ("Stretch", false, true));
        assert!(!l.add("   "));
        assert!(l.add(&"x".repeat(MOST * 2)));
        assert_eq!(l.tasks[2].text.len(), MOST);
    }

    #[test]
    fn ticking_a_task_done_once_removes_it() {
        let mut l = list();
        l.tick(0);
        assert_eq!(texts(&l), [("Call the bank", true, false), ("Stretch", true, true)]);
    }

    #[test]
    fn the_card_grows_with_the_list_up_to_a_limit() {
        assert_eq!(tall(0), tall(1));
        assert!(tall(2) > tall(1));
        assert_eq!(tall(ROWS), tall(ROWS + 7));
        assert_eq!((end(ROWS), end(ROWS + 2)), (0.0, ROW * 2.0));
    }

    #[test]
    fn saving_makes_the_folder_and_loading_finds_it() {
        let dir = std::env::temp_dir().join(format!("skylight-todo-{}", std::process::id()));
        let file = dir.join("todo.txt");
        assert_eq!(load(file.clone()), (List::default(), Some(file.clone())));
        save(&file, &list()).unwrap();
        assert_eq!(load(file.clone()).0, list());
        fs::remove_dir_all(&dir).unwrap();
    }

    fn at(text: &str) -> Stamp {
        Stamp::read(text).unwrap()
    }

    const TIMED: &str = "day = 2026-12-25\n[ ] once  Send the report\ndue = 2026-12-25 15:00 once\n\
        [ ] daily Stretch\ndue = 2026-12-25 09:00 weekdays told\nlater = 2026-12-25 09:10\n[ ] daily Water\n[ ] once  Call\ndue = 2026-12-28 10:00 once\n";

    #[test]
    fn times_are_kept_and_an_older_version_still_finds_its_tasks() {
        let l = List::parse(TIMED);
        assert_eq!(l.write(), TIMED);
        assert_eq!(List::parse(&l.write()), l);
        assert_eq!((l.tasks[1].repeat, l.tasks[1].due.unwrap().told), (Repeat::Weekdays, true));
        assert_eq!((l.tasks[2].repeat, l.tasks[2].due), (Repeat::Daily, None));
        // The lines that are new are none a list from before could have.
        for line in TIMED.lines().filter(|l| l.starts_with("due") || l.starts_with("later")) {
            assert!(!line.starts_with('[') && !line.starts_with("day = "));
        }
        // Nonsense, and times that belong to nothing.
        let odd = List::parse("due = 2026-12-25 15:00 once\nlater = x\n[ ] once  A\ndue = tomorrow\nlater = 2026-12-25 15:00\n[ ] daily B\ndue = 2026-12-25 15:00 monthly\n");
        assert_eq!(odd.tasks[0].due, None);
        assert_eq!((odd.tasks[1].repeat, odd.tasks[1].due), (Repeat::Daily, Some(Due::new(at("2026-12-25 15:00")))));
    }

    #[test]
    fn tasks_are_told_once_each_and_those_that_are_done_not_at_all() {
        let mut l = List::parse(TIMED);
        assert_eq!(l.next(), Some(at("2026-12-25 09:10")));
        let ids = |told: Vec<Told>| told.iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(l.ring(at("2026-12-25 09:09"))), [] as [u32; 0]);
        assert_eq!(ids(l.ring(at("2026-12-25 09:10"))), [1]);
        l.tick(3);
        assert_eq!(l.tasks.len(), 3);
        assert_eq!(ids(l.ring(at("2026-12-25 16:00"))), [0]);
        assert_eq!(l.next(), None);
        // On Saturday the one for weekdays waits for Monday.
        assert!(l.roll("2026-12-26"));
        assert_eq!(l.next(), Some(at("2026-12-28 09:00")));
        l.tick(1);
        assert_eq!(l.next(), None);
    }

    #[test]
    fn a_task_for_another_day_is_not_counted_yet() {
        let mut l = List::parse(TIMED);
        assert_eq!(l.left(), 3);
        l.roll("2026-12-28");
        assert_eq!(l.left(), 4);
    }

    #[test]
    fn a_picked_day_shows_its_tasks_and_takes_new_ones() {
        let mut l = List::parse(TIMED);
        let day = |text: &str| first_minute(text).map(Stamp::day);
        let texts = |l: &List, on| l.on(on).iter().map(|at| l.tasks[*at].text.clone()).collect::<Vec<_>>();
        assert_eq!(texts(&l, None).len(), 4);
        // The weekdays one comes back on Monday, beside the one set for then.
        assert_eq!(texts(&l, day("2026-12-28")), ["Stretch", "Call"]);
        // Those without a time are on no other day, as they give it no dot.
        assert_eq!(texts(&l, day("2026-12-27")), [] as [&str; 0]);
        assert!(l.add_on("Dentist", day("2026-12-27")));
        assert_eq!(texts(&l, day("2026-12-27")), ["Dentist"]);
        // A day, but no time: nothing rings.
        assert_eq!((l.tasks[4].due, l.tasks[4].date), (None, day("2026-12-27")));
        assert!(!l.add_on("  ", day("2026-12-27")));
        assert_eq!(l.tasks.len(), 5);
        assert!(l.add_on("Now", None));
        assert_eq!((l.tasks[5].due, l.tasks[5].date), (None, None));
        assert_eq!(List::parse(&l.write()), l);
    }

    #[test]
    fn a_task_of_a_later_day_is_not_in_the_list_of_today() {
        let mut l = list();
        let day = |text: &str| first_minute(text).map(Stamp::day);
        let shown = |l: &List| l.today().iter().map(|at| l.tasks[*at].text.clone()).collect::<Vec<_>>();
        let all = shown(&l);
        assert!(l.add_on("Sign", day("2026-12-25")));
        assert_eq!((shown(&l), l.left()), (all.clone(), 1));
        assert_eq!(l.next(), None);
        // A time taken away leaves the day it was for.
        let id = l.tasks[3].id;
        l.set(id, Some((at("2026-12-26 10:00"), Repeat::Once)));
        assert_eq!((l.tasks[3].date, shown(&l)), (None, all.clone()));
        l.set(id, None);
        assert_eq!((l.tasks[3].date, l.tasks[3].due), (day("2026-12-26"), None));
        // On its day it is in the list, and stays there until it is done.
        for today in ["2026-12-26", "2026-12-28"] {
            assert!(l.roll(today));
            assert!(shown(&l).contains(&"Sign".into()));
        }
    }

    #[test]
    fn a_time_can_be_set_and_taken_away() {
        let mut l = list();
        let now = at("2026-12-23 12:00");
        l.set(0, Some((at("2026-12-24 09:00"), Repeat::Weekly)));
        assert_eq!((l.tasks[0].repeat, l.next()), (Repeat::Weekly, Some(at("2026-12-24 09:00"))));
        l.set(0, None);
        assert_eq!((l.tasks[0].repeat, l.tasks[0].due), (Repeat::Daily, None));
        l.set(99, None);
        // Made daily after its time, it begins tomorrow.
        l.set(0, Some((at("2026-12-23 09:00"), Repeat::Once)));
        l.repeat(0, now);
        assert_eq!(l.next(), Some(at("2026-12-24 09:00")));
        // A task that was removed and brought back keeps its own.
        let task = l.tasks[0].clone();
        l.remove(0);
        l.restore(0, task);
        assert_eq!((l.find(0), l.next()), (Some(0), Some(at("2026-12-24 09:00"))));
    }
}
