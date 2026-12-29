//! AI tools: limits as rings, and what each session is doing.

use super::command::{self, Kind, Row, WIDE};
use super::draft::{self, Draft, Key, FIELD};
use super::mascot::{self, Mascot};
use super::parts::tinted;
use super::telling::{self, Teller};
use super::tick::Tick;
use super::touch::Bead;
use crate::i18n::{fill, sandbox_text, tr, SANDBOX};
use crate::theme::ink;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::launch;
use crate::render::icons;
use crate::render::text::{style, Align, Style, Text};
use crate::shape::Shape;
use crate::sources::ai::{self, Answer, Ask, Desk, Limit, Limits, Phase, Question, Update, Want};
use crate::ui::{Canvas, Layer, Ui};
use crate::window::tallest;
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::UI::Composition::{CompositionObject, ContainerVisual};

use super::clock::moment;

const PAD: f32 = 22.0;
const ROW: f32 = 84.0;
const TOP: f32 = 8.0;
const COMPACT: f32 = 204.0;
const TOOLS: usize = ai::TOOLS.len();
/// Seconds after which a card at rest says how old the figures are.
const STALE: i64 = 600;
/// The one that keeps a log, and the one that cannot wait long for a reply.
const LOGGED: usize = 1;
const AGENT: usize = 2;
/// Most room one tool can need in the wide bar.
const GAUGE: f32 = 120.0;
/// Sizes of the figures.
const SMALL: f32 = 18.0;
const LARGE: f32 = 22.0;
const HERO: f32 = 38.0;
/// The mark stays this long before it turns into a tick.
const TURN: u64 = 520;
/// Older readings are dimmed.
const OLD: i64 = 3600;
/// Finished work stays on the island this long.
const LINGER: i64 = 20;
/// Work with no sign of life for this long has probably crashed.
const LOST: i64 = 900;
const LIST: f32 = 40.0;
const MAX_LIST: usize = 4;
/// Reply page: a bar on top, then at most this much text.
const HEAD: f32 = 54.0;
const PAGE: f32 = 256.0;
pub(super) const BODY: Style = style(14.0, 450.0, Align::Left);
const ASK_TOP: f32 = 64.0;
/// The most room a command, plan or question gets before it has to be scrolled,
/// and what it keeps even where the screen is too low for the whole card.
const ASK_MOST: f32 = PAGE;
const ASK_LEAST: f32 = 108.0;
/// Its text fades over this much, in steps, at an edge with more of it beyond.
const FADE: f32 = 20.0;
const STEPS: usize = 5;
const BUTTON: f32 = 36.0;
/// Hand the question back to the tool's own prompt after this long.
const PATIENCE: i64 = 60;
/// The same for choices and plans, which take reading.
const THINKING: i64 = 240;
/// The third tool cannot go on while a reply may still come, so it is let go
/// this soon, or this late when the user has the reply open.
const HOLD: i64 = 20;
const WRITING: i64 = 280;
/// One option of a question, with the gap below it.
const OPTION: f32 = 46.0;
/// The tallest thing drawn on one sheet. A question with many options leaves its
/// text less room to stay within it.
const SHEET: f32 = 520.0;
/// Clicks this soon were meant for something else.
const SETTLE: Duration = Duration::from_millis(500);
/// How far beside its button a finger may be let go.
const NEAR: f32 = 16.0;
const NEWS_X: f32 = PAD + 56.0;
/// The line about a step: where it starts, the longest it gets, and the room for
/// the ring behind it.
const LINE_X: f32 = 35.0;
const LINE: f32 = 360.0;
const RING: f32 = 38.0;
const WORDS: Style = style(13.5, 500.0, Align::Left);
const NAME: Style = style(13.5, 650.0, Align::Left);
/// Between two parts of it.
const SPACE: f32 = 4.0;
/// Milliseconds the ring takes to go round.
const ROUND: u64 = 1100;
/// Room for the line with what the user wrote.
const SAID: f32 = 21.0;

type Rgb = (f32, f32, f32);
const GREEN: Rgb = (0.19, 0.82, 0.35);
const ORANGE: Rgb = (1.0, 0.62, 0.04);
const RED: Rgb = (1.0, 0.27, 0.23);

struct Session {
    id: String,
    phase: Phase,
    folder: String,
    pids: Vec<u32>,
    owner: Option<u32>,
    reply: Option<String>,
    /// What the user wrote here to begin this turn. Kept in memory only.
    said: Option<String>,
    /// Start of the current turn, and the last event.
    began: i64,
    at: i64,
}

impl Session {
    /// Phase as far as the bar is concerned: old news is no news.
    fn current(&self, now: i64) -> Option<Phase> {
        match self.phase {
            Phase::Done if now - self.at >= LINGER => None,
            Phase::Idle | Phase::Gone => None,
            phase => Some(phase),
        }
    }

    fn rank(&self) -> (u8, i64) {
        (match self.phase { Phase::Waiting => 2, Phase::Working => 1, _ => 0 }, self.at)
    }
}

#[derive(Default)]
struct Tool {
    limits: Option<Limits>,
    sessions: Vec<Session>,
}

impl Tool {
    /// Use of the short limit, or of the week if there is no short one.
    fn used(&self, now: i64) -> Option<f32> {
        let l = self.limits?;
        l.short.or(l.week).map(|l| l.now(now))
    }

    /// The session most worth showing: waiting, then working, then newest.
    fn top(&self) -> Option<&Session> {
        self.sessions.iter().max_by_key(|s| s.rank())
    }
}

/// Something the user should be told about right away.
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    tool: usize,
    pub waiting: bool,
    folder: String,
    pub pids: Vec<u32>,
    session: String,
    reply: Option<String>,
    said: Option<String>,
}

/// Everything known, without any drawing.
#[derive(Default)]
struct Model {
    tools: [Tool; TOOLS],
}

impl Model {
    fn apply(&mut self, tool: usize, update: Update, now: i64) -> Option<News> {
        let mut a = match update {
            Update::Limits(l) => {
                self.tools[tool].limits = Some(l);
                return None;
            }
            // A sign of life, and no more than that here.
            Update::Step(id, _) => {
                if let Some(s) = self.tools[tool].sessions.iter_mut().find(|s| s.id == id) {
                    s.at = now;
                }
                return None;
            }
            Update::Activity(a) => a,
        };
        let sessions = &mut self.tools[tool].sessions;
        let at = sessions.iter().position(|s| s.id == a.session);
        if a.phase == Phase::Gone {
            at.map(|i| sessions.remove(i));
            return None;
        }
        let before = at.map(|i| (sessions[i].phase, sessions[i].began));
        let began = match before {
            Some((Phase::Working | Phase::Waiting, began)) => began,
            _ => now,
        };
        // A turn that begins by itself was begun in the tool.
        let elsewhere = a.phase == Phase::Working && !matches!(before, Some((Phase::Working | Phase::Waiting, _)));
        let said = at.and_then(|i| sessions[i].said.take()).filter(|_| !elsewhere);
        if said.is_some() {
            a.reply = a.reply.map(unquote).filter(|r| !r.is_empty());
        }
        let new = Session {
            id: a.session.clone(), phase: a.phase, folder: a.folder.clone(), pids: a.pids.clone(),
            owner: a.owner, reply: a.reply.clone(), said: said.clone(), began, at: now,
        };
        match at {
            Some(i) => sessions[i] = new,
            None => sessions.push(new),
        }
        let changed = before.map(|b| b.0) != Some(a.phase);
        let tell = match a.phase {
            Phase::Waiting => changed,
            Phase::Done => changed,
            _ => false,
        };
        tell.then_some(News {
            tool, waiting: a.phase == Phase::Waiting, folder: a.folder, pids: a.pids,
            session: a.session, reply: a.reply, said,
        })
    }

    /// Drops sessions that closed. `open` tells whether a process still runs.
    fn expire(&mut self, now: i64, open: impl Fn(u32) -> bool) {
        for t in &mut self.tools {
            t.sessions.retain(|s| match (s.owner, s.phase) {
                (Some(owner), _) => open(owner),
                (None, Phase::Waiting) => true,
                _ => now - s.at < LOST,
            });
        }
    }

    fn live(&self, now: i64) -> bool {
        self.tools.iter().flat_map(|t| &t.sessions).any(|s| s.current(now).is_some())
    }

    /// Sessions with their tool, most urgent first.
    fn list(&self) -> Vec<(usize, &Session)> {
        let tools = self.tools.iter().enumerate();
        let mut all: Vec<_> = tools.flat_map(|(i, t)| t.sessions.iter().map(move |s| (i, s))).collect();
        all.sort_by_key(|(_, s)| std::cmp::Reverse(s.rank()));
        all.truncate(MAX_LIST);
        all
    }

    fn session(&self, tool: usize, id: &str) -> Option<&Session> {
        self.tools[tool].sessions.iter().find(|s| s.id == id)
    }

    fn known(&self) -> Vec<usize> {
        (0..TOOLS).filter(|i| self.tools[*i].limits.is_some() || !self.tools[*i].sessions.is_empty()).collect()
    }

    /// Tool with the most urgent session.
    fn front(&self) -> usize {
        self.list().first().map(|l| l.0).or(self.known().first().copied()).unwrap_or(0)
    }

    fn top(&self) -> Option<&Session> {
        self.tools.iter().filter_map(Tool::top).max_by_key(|s| s.rank())
    }

    /// Fullest short limit, for the small ring.
    fn fullest(&self, now: i64) -> Option<f32> {
        let used = self.tools.iter().filter_map(|t| t.limits?.short).map(|l| l.now(now));
        used.max_by(f32::total_cmp)
    }
}

/// A question on screen or in line for it.
struct Card {
    ask: Ask,
    since: i64,
    /// When it came to the front.
    shown: Option<Instant>,
    /// What a tool wants to do, as it is drawn. Empty for plans and questions,
    /// which wrap like other text.
    rows: Vec<Row>,
    /// Where each line of the text ends.
    ends: Vec<f32>,
    long: f32,
    /// Height of the box the text is shown in, which ends with a whole line.
    shows: f32,
    from: f32,
    /// The end of the text has been on screen.
    read: bool,
    /// Answers so far, one for each question. The last is being given.
    answers: Vec<Answer>,
    draft: Draft,
}

/// What a press on a card means.
#[derive(Debug, PartialEq)]
enum Press {
    Pick(usize),
    Write,
    Next,
    Nothing,
}

impl Card {
    fn page(&self) -> f32 {
        self.shows.max(18.0)
    }

    /// How far down it can be scrolled: to where a line begins, so that none is
    /// cut at the end either.
    fn end(&self) -> f32 {
        let least = self.long - self.page();
        if least <= 0.5 {
            return 0.0;
        }
        self.ends.iter().copied().find(|end| *end >= least - 0.5).unwrap_or(least)
    }

    /// Height of the card without its text.
    fn around(&self) -> f32 {
        match self.question() {
            Some(q) => ASK_TOP + 12.0 + q.options.len() as f32 * OPTION + FIELD + 16.0,
            None => ASK_TOP + 14.0 + BUTTON + 16.0,
        }
    }

    fn height(&self) -> f32 {
        self.page() + self.around()
    }

    /// Top of the options.
    fn options(&self) -> f32 {
        ASK_TOP + self.page() + 12.0
    }

    /// Top of the field for an answer of one's own.
    fn field(&self) -> f32 {
        self.height() - 16.0 - FIELD
    }

    fn question(&self) -> Option<&Question> {
        match &self.ask.want {
            Want::Choice(all) => all.get(self.answers.len().checked_sub(1)?),
            _ => None,
        }
    }

    fn text(&self) -> &str {
        match &self.ask.want {
            Want::Choice(_) => self.question().map_or("", |q| &q.text),
            Want::Leave { detail, .. } => detail,
        }
    }

    fn patience(&self) -> i64 {
        if matches!(self.ask.want, Want::Leave { plan: false, .. }) { PATIENCE } else { THINKING }
    }

    /// Allow needs the whole text to have been shown.
    fn can_allow(&self) -> bool {
        matches!(self.ask.want, Want::Leave { whole: true, .. }) && self.read
    }

    /// There is an answer to go on with.
    fn answered(&self) -> bool {
        !self.draft.empty() || self.answers.last().is_some_and(|a| !a.picks.is_empty())
    }

    /// `w` is the width of the card, here and in `measure`.
    fn press(&self, x: f32, y: f32, w: f32) -> Press {
        let Some(q) = self.question() else { return Press::Nothing };
        if !(PAD..=w - PAD).contains(&x) {
            return Press::Nothing;
        }
        if y >= self.field() {
            return if draft::on_button(x, (PAD, w - PAD * 2.0)) { Press::Next } else { Press::Write };
        }
        let row = (y - self.options()) / OPTION;
        // The gap between two options belongs to neither.
        let hit = row >= 0.0 && (row as usize) < q.options.len() && row.fract() * OPTION < OPTION - 6.0;
        if hit { Press::Pick(row as usize) } else { Press::Nothing }
    }

    fn pick(&mut self, i: usize) {
        let Some(answer) = self.answers.last_mut() else { return };
        match answer.picks.iter().position(|p| *p == i) {
            Some(at) => { answer.picks.remove(at); }
            None => answer.picks.push(i),
        }
        answer.picks.sort();
    }

    /// Moves to the next question. True when that was the last.
    fn next(&mut self) -> bool {
        let text = self.draft.take();
        if let Some(answer) = self.answers.last_mut() {
            answer.text = text;
        }
        let Want::Choice(all) = &self.ask.want else { return true };
        if self.answers.len() >= all.len() {
            return true;
        }
        self.answers.push(Answer::default());
        false
    }

    /// `tallest` is the most that the screen has room for.
    fn measure(&mut self, on: &Text, w: f32, tallest: f32) -> Result<()> {
        let wide = w - PAD * 2.0;
        (self.rows, self.ends) = match &self.ask.want {
            Want::Leave { tool, detail, plan: false, shell, .. } => {
                let (notice, text) = match detail.strip_prefix(SANDBOX) {
                    Some(rest) => (sandbox_text(SANDBOX), rest),
                    None => ("".into(), detail.as_str()),
                };
                let (rows, _) = command::lay(on, &notice, text, command::escape(*shell, tool), wide)?;
                let ends = rows.iter().map(|r| r.top + r.high).collect();
                (rows, ends)
            }
            _ => {
                let lines = on.line_heights(&sandbox_text(self.text()), BODY, wide)?;
                let ends = lines.into_iter().scan(0.0, |top, high| {
                    *top += high;
                    Some(*top)
                });
                (vec![], ends.collect())
            }
        };
        self.long = self.ends.last().copied().unwrap_or(0.0);
        let room = (SHEET.min(tallest) - self.around()).clamp(ASK_LEAST, ASK_MOST);
        // As many whole lines as there is room for.
        self.shows = self.ends.iter().copied().take_while(|end| *end <= room + 0.5).last().unwrap_or(room);
        self.from = 0.0;
        self.read = self.end() == 0.0;
        Ok(())
    }

    /// After the font or the language changed, or the screen. The place in the
    /// text stays unless that moved it.
    fn again(&mut self, on: &Text, w: f32, tallest: f32) -> Result<()> {
        let (rows, long, from, read) = (std::mem::take(&mut self.rows), self.long, self.from, self.read);
        self.measure(on, w, tallest)?;
        if self.rows == rows && self.long == long {
            let end = self.end();
            self.from = from.min(end);
            self.read = read || self.from >= end - 1.0;
        }
        Ok(())
    }
}

pub struct Ai {
    model: Model,
    news: Option<News>,
    /// Questions waiting for an answer; the first is on screen.
    asks: VecDeque<Card>,
    /// Finished sessions that take a reply, and since when.
    desks: Vec<(Desk, i64)>,
    /// The reply being written, for the session that is open.
    draft: Draft,
    /// The keyboard belongs to the field on screen.
    typing: bool,
    /// The last reply did not arrive.
    failed: bool,
    /// Session whose reply is open, and how far down it is scrolled.
    reading: Option<(usize, String, f32)>,
    /// Height of the open reply and lines of the preview.
    long: f32,
    preview: u32,
    /// Window belonging to the pressed row.
    aim: Option<Vec<u32>>,
    form: Form,
    /// Usage in the bar as a number instead of a circle.
    pub numbers: bool,
    /// Tell what the tools do.
    pub steps: bool,
    teller: Teller,
    /// The line about it as last drawn, how long it is, and the ring that turns.
    told: (usize, Vec<telling::Part>),
    line_width: f32,
    line: Layer,
    round: Layer,
    turning: bool,
    mark: Layer,
    ring: Layer,
    rows: Layer,
    banner: Layer,
    bubble: Layer,
    gauges: [Layer; TOOLS],
    /// Figures for the bar and pill, and for the open view.
    small: [Mascot; TOOLS],
    large: [Mascot; TOOLS],
    /// Finished work: the mark turns into a tick, big in the preview.
    hero: [Mascot; TOOLS],
    done: Tick,
    ticks: [Tick; TOOLS],
    /// False when the preview still has to play that.
    cheered: bool,
    /// Room each gauge needs for its text.
    widths: [f32; TOOLS],
    /// Where the open view is.
    col: Column,
    /// Deny and allow.
    keys: [Bead; 2],
    /// Since when the question was on screen whose button is held, and whether
    /// that is the one that allows.
    held: Option<(Option<Instant>, bool)>,
}

impl Ai {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let blank = |size| ui.layer(size, |_| Ok(()));
        let figures = |size| each(|i| Mascot::new(ui, main, i, size));
        let rows = blank((W, SHEET))?;
        let on: ContainerVisual = rows.visual.cast()?;
        let me = Self {
            model: Model::default(),
            news: None,
            asks: VecDeque::new(),
            desks: vec![],
            draft: Draft::default(),
            typing: false,
            failed: false,
            reading: None,
            long: 0.0,
            preview: 0,
            aim: None,
            form: Form::Hidden,
            numbers: false,
            steps: true,
            teller: Teller::default(),
            told: (0, vec![]),
            line_width: 0.0,
            // Neither takes memory before it is needed.
            line: blank((1.0, 1.0))?,
            round: blank((1.0, 1.0))?,
            turning: false,
            mark: blank((PILL, PILL))?,
            ring: blank((PILL, PILL))?,
            rows,
            banner: blank((W, 142.0))?,
            bubble: blank((PILL, PILL))?,
            gauges: each(|_| blank((GAUGE, PILL)))?,
            small: figures(SMALL)?,
            large: figures(LARGE)?,
            hero: figures(HERO)?,
            done: Tick::new(ui, &main.content, HERO, true)?,
            ticks: each(|_| Tick::new(ui, &main.content, SMALL, false))?,
            cheered: false,
            widths: [0.0; TOOLS],
            col: Column::card(),
            keys: [Bead::button(ui, &on, false)?, Bead::button(ui, &on, false)?],
            held: None,
        };
        let put = main.content.Children()?;
        for (layer, x) in [
            (&me.mark, left(COMPACT) + 1.0),
            (&me.ring, left(COMPACT) + COMPACT - PILL - 1.0),
            (&me.rows, left(W)),
            (&me.banner, left(W)),
            (&me.line, 0.0),
            (&me.round, 0.0),
        ] {
            layer.visual.SetOffset(ui.v3((x, 0.0)))?;
            put.InsertAtTop(&layer.visual)?;
        }
        for gauge in &me.gauges {
            put.InsertAtTop(&gauge.visual)?;
        }
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    pub fn apply(&mut self, ui: &Ui, tool: usize, update: Update) -> Result<Option<News>> {
        if let Update::Activity(a) = &update {
            // The log says "working" even while its tool waits for the user.
            let asked = |c: &Card| c.ask.from == tool && c.ask.session == a.session;
            if tool == LOGGED && a.phase == Phase::Working && a.mark.is_none() && self.asks.iter().any(asked) {
                return Ok(None);
            }
            self.settle(a);
            if a.phase != Phase::Done {
                self.desks.retain(|(d, _)| d.session != a.session);
            }
        }
        self.hear(tool, &update, Instant::now());
        let news = self.model.apply(tool, update, ai::now());
        if let Some(card) = self.asks.front_mut() {
            card.shown.get_or_insert_with(Instant::now);
        }
        self.draw(ui)?;
        Ok(news)
    }

    /// Follows who begins, goes on and ends, for the line about it. The model
    /// still has what was before.
    fn hear(&mut self, tool: usize, update: &Update, now: Instant) {
        let phase = |id: &str| self.model.session(tool, id).map(|s| s.phase);
        match update {
            // One that comes late must not speak for a session that waits.
            Update::Step(id, step) if self.steps && phase(id) == Some(Phase::Working) => {
                self.teller.step((tool, id.clone()), step.clone(), now);
            }
            Update::Activity(a) if a.phase == Phase::Working => {
                let busy = matches!(phase(&a.session), Some(Phase::Working | Phase::Waiting));
                // The third tool does not tell a prompt from what follows it.
                if self.steps && (a.prompt || tool == AGENT && !busy) {
                    self.teller.begin((tool, a.session.clone()), now);
                }
            }
            Update::Activity(a) => self.teller.over(&(tool, a.session.clone()), now),
            _ => {}
        }
    }

    /// What each session does, if that matters now, and the processes whose window
    /// it is in.
    pub fn told(&self) -> Vec<(Phase, &[u32])> {
        let now = ai::now();
        self.model.list().into_iter().filter_map(|(_, s)| Some((s.current(now)?, s.pids.as_slice()))).collect()
    }

    /// How much of the fullest short limit is used, in percent.
    pub fn used(&self) -> Option<u32> {
        self.model.fullest(ai::now()).map(|u| (u * 100.0).round() as u32)
    }

    /// True while there is something to tell about a tool at work.
    pub fn telling(&self) -> bool {
        self.teller.told().is_some()
    }

    /// Until `tell_on` has something to do.
    pub fn telling_for(&self) -> Option<Duration> {
        self.teller.wait(Instant::now())
    }

    /// Goes on to what is told next, or ends it.
    pub fn tell_on(&mut self, ui: &Ui) -> Result<()> {
        self.teller.tick(Instant::now());
        self.draw(ui)
    }

    /// Something else is on the island now, or this is not wanted any more.
    pub fn hush(&mut self) {
        self.teller.hush(Instant::now());
    }

    /// Writes the line, if it says something else than before.
    fn draw_line(&mut self, ui: &Ui, afresh: bool) -> Result<()> {
        let Some(told) = self.teller.told() else { return Ok(()) };
        let (tool, id) = &told.who;
        let Some(s) = self.model.session(*tool, id) else { return Ok(()) };
        let among = self.model.tools[*tool].sessions.len() > 1;
        let new = (*tool, telling::line(&label(*tool), told.step.as_ref(), &s.folder, among));
        if new == self.told && !afresh {
            return Ok(());
        }
        let how = |part: &telling::Part| if part.bold { NAME } else { WORDS };
        let gap = |i: usize| if i > 0 && new.1[i].apart { SPACE } else { 0.0 };
        let mut widths = vec![];
        for part in &new.1 {
            widths.push(ui.text.width(&part.text, how(part))?.ceil() + 1.0);
        }
        let all = widths.iter().sum::<f32>() + (0..widths.len()).map(gap).sum::<f32>();
        telling::fit(&mut widths, all - LINE);
        let (mut places, mut x) = (vec![], 0.0);
        for (i, part) in new.1.iter().enumerate() {
            x += gap(i);
            places.push((part, how(part), x, widths[i]));
            x += widths[i];
        }
        self.line_width = x;
        self.line.resize(ui, (x.max(1.0), PILL))?;
        self.line.redraw(ui, |c| {
            for (part, how, x, wide) in places {
                let ink = c.white(if part.bold { 1.0 } else { 0.62 })?;
                c.text.draw(c.dc, &part.text, how, (x, 0.0, wide, PILL), &ink)?;
            }
            Ok(())
        })?;
        self.round.resize(ui, (PILL, PILL))?;
        self.round.redraw(ui, |c| {
            let (middle, tint) = ((PILL / 2.0, PILL / 2.0), mascot::tint(new.0));
            c.arc(middle, 7.5, 2.6, 1.0, &c.color(tint, 0.25)?)?;
            c.arc(middle, 7.5, 2.6, 0.28, &c.color(tint, 1.0)?)
        })?;
        if self.form == Form::Step && !self.told.1.is_empty() && ui.motion {
            self.line.pulse(ui)?;
        }
        self.told = new;
        Ok(())
    }

    /// Puts the line and its ring in place.
    fn place_line(&mut self, ui: &Ui, show: bool) -> Result<()> {
        let from = left(self.size(Form::Step).0);
        if show {
            ui.put(&self.line.visual, ui.v3((from + LINE_X, 0.0)))?;
            ui.put(&self.round.visual, ui.v3((from + LINE_X + self.line_width + (RING - PILL) / 2.0, 0.0)))?;
        }
        let turn = show && ui.motion;
        if turn != self.turning {
            self.turning = turn;
            if turn {
                return mascot::spin(ui, &self.round.visual.cast::<CompositionObject>()?, ROUND);
            }
            self.round.visual.StopAnimation(&"RotationAngleInDegrees".into())?;
            self.round.visual.SetRotationAngleInDegrees(0.0)?;
        }
        Ok(())
    }

    /// True while a permission request is on screen.
    pub fn asking(&self) -> bool {
        self.news.as_ref().is_some_and(|n| n.waiting)
    }

    /// True when the alert on screen asks for something already answered.
    pub fn answered(&self) -> bool {
        self.news.as_ref().is_some_and(|n| {
            n.waiting && self.model.tools[n.tool].top().is_none_or(|s| s.phase != Phase::Waiting)
        })
    }

    /// Shows `news` instead of the overview while the alert lasts.
    pub fn has_news(&self) -> bool {
        self.news.is_some() || self.has_asks()
    }

    pub fn announce(&mut self, ui: &Ui, news: Option<News>) -> Result<()> {
        self.news = news;
        self.cheered = false;
        self.done.again();
        self.draw(ui)
    }

    pub fn expire(&mut self, ui: &Ui) -> Result<()> {
        let open = |pid| crate::sources::apps::exe(pid).is_some();
        // A tool that closed takes no reply. Letting go ends the program that
        // waits for one, which would otherwise stay as long as the island does.
        let model = &self.model;
        self.desks.retain(|(d, _)| model.session(d.from, &d.session).and_then(|s| s.owner).is_none_or(open));
        self.model.expire(ai::now(), open);
        let told = self.teller.told().map(|t| t.who.clone());
        if let Some(who) = told.filter(|(tool, id)| self.model.session(*tool, id).is_none()) {
            self.teller.over(&who, Instant::now());
        }
        self.draw(ui)
    }

    pub fn live(&self) -> bool {
        self.model.live(ai::now())
    }

    /// Puts a question on screen, or in line behind the first.
    pub fn ask(&mut self, ui: &Ui, ask: Ask) -> Result<()> {
        let answers = if matches!(ask.want, Want::Choice(_)) { vec![Answer::default()] } else { vec![] };
        let mut card = Card {
            ask, since: ai::now(), shown: None, rows: vec![], ends: vec![], long: 0.0, shows: 0.0, from: 0.0, read: false, answers,
            draft: Draft::default(),
        };
        card.measure(&ui.text, self.col.width, tallest(ui.scale))?;
        self.asks.push_back(card);
        self.front(ui)
    }

    /// Keeps the line to a finished session open for a reply.
    pub fn seat(&mut self, ui: &Ui, desk: Desk) -> Result<()> {
        self.desks.retain(|(d, _)| d.session != desk.session);
        self.desks.push((desk, ai::now()));
        self.draw(ui)
    }

    /// Lets go of sessions that cannot or should not wait any longer. Tells
    /// whether one left, and whether another needs watching.
    pub fn sort_desks(&mut self, ui: &Ui) -> Result<(bool, bool)> {
        let (before, now) = (self.desks.len(), ai::now());
        let open = self.reading.as_ref().map(|r| &r.1);
        self.desks.retain(|(d, at)| {
            let most = if open == Some(&d.session) { WRITING } else { HOLD };
            d.waiting() && (d.from != AGENT || now - at < most && !launch::in_front(&d.pids))
        });
        let left = self.desks.len() != before;
        if left {
            self.draw(ui)?;
        }
        Ok((left, self.desks.iter().any(|(d, _)| d.from == AGENT)))
    }

    /// True when a reply can reach this session.
    fn hears(&self, tool: usize, s: &Session) -> bool {
        if !matches!(s.phase, Phase::Done | Phase::Idle) {
            return false;
        }
        match tool {
            LOGGED => ai::program(&s.pids).is_some(),
            _ => self.desks.iter().any(|(d, _)| d.from == tool && d.session == s.id && d.waiting()),
        }
    }

    /// The user writes, so keys belong here and the island must stay.
    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn stop_typing(&mut self, ui: &Ui) -> Result<()> {
        self.typing = false;
        self.draw(ui)
    }

    /// The field on screen.
    fn field(&mut self) -> Option<&mut Draft> {
        if self.form != Form::Expanded {
            return None;
        }
        if !self.asks.is_empty() {
            return self.asks.front_mut().filter(|c| c.question().is_some()).map(|c| &mut c.draft);
        }
        let open = self.news.is_none() && self.open_reply().is_some_and(|(tool, s, ..)| self.hears(tool, s));
        open.then_some(&mut self.draft)
    }

    /// Takes a typed key. True when the clipboard is wanted.
    pub fn key(&mut self, ui: &Ui, unit: u16) -> Result<bool> {
        if !self.typing {
            return Ok(false);
        }
        self.failed = false;
        match self.field().map(|f| f.key(unit)) {
            Some(Key::Paste) => return Ok(true),
            Some(Key::Changed) => self.draw(ui)?,
            Some(Key::Send) => self.send(ui)?,
            Some(Key::Leave) | None => self.stop_typing(ui)?,
            Some(Key::Nothing) => {}
        }
        Ok(false)
    }

    pub fn paste(&mut self, ui: &Ui, text: &str) -> Result<()> {
        if let Some(field) = self.field() {
            field.put(text);
        }
        self.draw(ui)
    }

    /// Sends what is on screen: the answer to a question, or a reply.
    fn send(&mut self, ui: &Ui) -> Result<()> {
        if let Some(card) = self.asks.front_mut() {
            if !card.answered() {
                return Ok(());
            }
            self.typing = false;
            if !card.next() {
                card.shown = Some(Instant::now());
                card.measure(&ui.text, self.col.width, tallest(ui.scale))?;
                return self.draw(ui);
            }
            if let Some(card) = self.asks.pop_front() {
                self.resume(card.ask.from, &card.ask.session);
                card.ask.choose(&card.answers);
            }
            return self.front(ui);
        }
        let Some((tool, s, ..)) = self.open_reply() else { return Ok(()) };
        if self.draft.empty() || !self.hears(tool, s) {
            return Ok(());
        }
        let (id, program) = (s.id.clone(), if tool == LOGGED { ai::program(&s.pids) } else { None });
        let text = self.draft.take();
        let said = quote(&text);
        match (program, self.desks.iter().position(|(d, _)| d.from == tool && d.session == id)) {
            (Some(program), _) => ai::queue(program, id.clone(), text),
            (None, Some(i)) => self.desks.remove(i).0.send(&text),
            (None, None) => return Ok(()),
        }
        self.resume(tool, &id);
        if let Some(s) = self.model.tools[tool].sessions.iter_mut().find(|s| s.id == id) {
            s.said = Some(said);
        }
        if self.steps {
            self.teller.begin((tool, id), Instant::now());
        }
        self.typing = false;
        self.reading = None;
        self.draw(ui)
    }

    /// Shows a session as working until it reports by itself.
    fn resume(&mut self, tool: usize, id: &str) {
        if let Some(s) = self.model.tools[tool].sessions.iter_mut().find(|s| s.id == id) {
            (s.phase, s.began, s.at) = (Phase::Working, ai::now(), ai::now());
        }
    }

    /// Puts a reply that did not arrive back in its field. False when its
    /// session is gone.
    pub fn unsent(&mut self, ui: &Ui, id: String, text: String) -> Result<bool> {
        let Some(s) = self.model.tools[LOGGED].sessions.iter_mut().find(|s| s.id == id) else { return Ok(false) };
        s.phase = Phase::Idle;
        s.said = None;
        self.read(ui, LOGGED, id)?;
        self.draft.text = text;
        self.failed = true;
        self.draw(ui)?;
        Ok(true)
    }

    pub fn has_asks(&self) -> bool {
        !self.asks.is_empty()
    }

    /// Lets go of questions that were answered elsewhere, ran out of time or
    /// whose window is in front. True when one left.
    pub fn sort_asks(&mut self, ui: &Ui) -> Result<bool> {
        let (before, now) = (self.asks.len(), ai::now());
        self.asks.retain(|c| now - c.since < c.patience() && c.ask.waiting() && !launch::in_front(&c.ask.pids));
        if self.asks.len() == before {
            return Ok(false);
        }
        self.front(ui)?;
        Ok(true)
    }

    /// Leaves every question to the tool's own prompt.
    pub fn drop_asks(&mut self) {
        self.asks.clear();
    }

    fn front(&mut self, ui: &Ui) -> Result<()> {
        if let Some(card) = self.asks.front_mut() {
            card.shown.get_or_insert_with(Instant::now);
        }
        self.draw(ui)
    }

    /// The call was made or the turn is over, so the question is settled.
    fn settle(&mut self, a: &ai::Activity) {
        self.asks.retain(|c| {
            c.ask.session != a.session
                || (a.phase == Phase::Waiting)
                || (a.phase == Phase::Working && a.mark.is_some() && a.mark != c.ask.mark)
        });
    }

    /// Turns the preview on screen into the whole reply. False when there is
    /// none.
    pub fn read_news(&mut self, ui: &Ui) -> Result<bool> {
        if self.has_asks() {
            return Ok(false);
        }
        let Some(news) = self.news.take_if(|n| n.reply.is_some()) else { return Ok(false) };
        self.read(ui, news.tool, news.session)?;
        Ok(true)
    }

    fn read(&mut self, ui: &Ui, tool: usize, id: String) -> Result<()> {
        let reply = self.model.session(tool, &id).and_then(|s| s.reply.as_deref());
        self.long = ui.text.height(reply.unwrap_or(""), BODY, self.col.width - PAD * 2.0)?;
        if self.reading.as_ref().is_none_or(|r| r.1 != id) {
            self.draft = Draft::default();
            self.failed = false;
        }
        self.reading = Some((tool, id, 0.0));
        self.draw(ui)
    }

    /// True once this tool told us anything.
    pub fn heard(&self, tool: usize) -> bool {
        self.model.known().contains(&tool)
    }

    /// The user switched this tool off.
    pub fn disconnect(&mut self, ui: &Ui, tool: usize) -> Result<()> {
        self.model.tools[tool] = Tool::default();
        if self.teller.told().is_some_and(|t| t.who.0 == tool) {
            self.hush();
        }
        self.asks.retain(|c| c.ask.from != tool);
        self.desks.retain(|(d, _)| d.from != tool);
        self.news = None;
        self.reading = None;
        self.draw(ui)
    }

    pub fn forget_replies(&mut self) {
        self.reading = None;
        self.news = None;
        self.desks.clear();
        for s in self.model.tools.iter_mut().flat_map(|t| &mut t.sessions) {
            (s.reply, s.said) = (None, None);
        }
    }

    /// The open reply, unless its session went away or moved on.
    fn open_reply(&self) -> Option<(usize, &Session, &str, f32)> {
        let (tool, id, from) = self.reading.as_ref()?;
        let session = self.model.session(*tool, id)?;
        Some((*tool, session, session.reply.as_deref()?, *from))
    }

    fn page(&self) -> f32 {
        self.long.clamp(20.0, PAGE)
    }

    /// Top of the open reply, below what the user wrote.
    fn text_top(&self) -> f32 {
        HEAD + if self.open_reply().is_some_and(|(_, s, ..)| s.said.is_some()) { SAID + 3.0 } else { 0.0 }
    }

    /// Top of the session list.
    fn list_top(&self) -> f32 {
        TOP + ROW * self.model.known().len() as f32
    }

    /// Worth opening even when no session is running.
    pub fn ready(&self) -> bool {
        !self.model.known().is_empty()
    }

    /// The buttons of the question on screen.
    fn draw_keys(&mut self, ui: &Ui) -> Result<()> {
        let from = self.col.from;
        let shown = self.asks.front().and_then(|card| match card.ask.want {
            Want::Leave { whole, plan, .. } => Some((card, whole, plan)),
            _ => None,
        });
        let Some((card, whole, plan)) = shown else { return self.keys.iter().try_for_each(Bead::hide) };
        let areas = keys(card, self.col.width);
        let bold = style(15.0, 620.0, Align::Center);
        let [deny, allow] = &mut self.keys;
        deny.write(ui, from, areas[0], |c| {
            let area = (0.0, 0.0, areas[0].2, BUTTON);
            c.text.draw(c.dc, if plan { tr("Keep planning") } else { tr("Deny") }, bold, area, &c.white(1.0)?)
        })?;
        let ready = card.can_allow();
        let text = match (ready, whole) {
            (true, _) => if plan { tr("Start") } else { tr("Allow") },
            (_, true) => if plan { tr("Scroll to start") } else { tr("Scroll to allow") },
            _ => if plan { tr("Too long to start here") } else { tr("Too long to allow") },
        };
        allow.write(ui, from, areas[1], |c| {
            let area = (0.0, 0.0, areas[1].2, BUTTON);
            if ready {
                c.pill(area, &c.white(0.95)?);
            }
            let front = if ready { c.color(crate::theme::inverse(), 1.0)? } else { c.white(0.5)? };
            c.text.draw(c.dc, text, bold, area, &front)
        })
    }

    /// Answers if the button is let go where it was pressed, so that one can
    /// still think better of it. Only the question it was pressed for.
    fn let_go(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let Some((shown, allow)) = self.held.take() else { return Ok(false) };
        let w = self.col.width;
        let Some(card) = self.asks.front().filter(|c| c.shown == shown && c.question().is_none()) else { return Ok(true) };
        if !lets_go_on(keys(card, w)[allow as usize], allow, w, x, y) || (allow && !card.can_allow()) {
            return Ok(true);
        }
        if let Some(card) = self.asks.pop_front() {
            self.resume(card.ask.from, &card.ask.session);
            card.ask.answer(allow);
        }
        self.front(ui)?;
        Ok(true)
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        if self.form == Form::Expanded {
            self.draw_keys(ui)?;
        }
        let now = ai::now();
        if self.open_reply().is_none() {
            self.reading = None;
        }
        self.typing = self.typing && self.field().is_some();
        if let Some(reply) = self.news.as_ref().and_then(|n| n.reply.as_deref()) {
            self.preview = ui.text.lines(&reply.replace("\n\n", "\n"), BODY, self.col.width - NEWS_X - PAD)?.min(3);
        }
        for i in self.model.known() {
            self.widths[i] = gauge(ui, self.numbers, i, &self.model.tools[i], now)?.2;
        }
        self.draw_line(ui, false)?;
        self.place_line(ui, self.form == Form::Step)?;
        self.place_mascots(ui)?;
        let middle = (PILL / 2.0, PILL / 2.0);
        let glyph = match self.model.top().and_then(|s| s.current(now)) {
            Some(Phase::Waiting) => Some((&icons::ALERT, ORANGE)),
            Some(Phase::Done) => Some((&icons::CHECK, GREEN)),
            _ => None,
        };
        let front = self.model.front();
        let used = self.model.fullest(now);
        match self.form {
            // Only the bubble can be on screen while hidden.
            Form::Hidden => self.bubble.redraw(ui, |c| {
                ring(c, middle, 11.5, 2.6, used.unwrap_or(0.0))?;
                match glyph {
                    Some((_, ORANGE)) => badge(c, middle, 7.5),
                    Some((glyph, tint)) => tinted(c, glyph, middle, 14.0, tint, 1.0),
                    None => mascot::draw(c, front, middle, 13.0, 1.0),
                }
            }),
            Form::Compact | Form::Wings(..) => {
                self.mark.redraw(ui, |c| match glyph {
                    // The tick draws itself.
                    Some((_, ORANGE)) => badge(c, middle, 10.0),
                    _ => Ok(()),
                })?;
                // A number is that of the tool whose mark is beside it.
                let numbers = self.numbers;
                let used = if numbers { self.model.tools[front].used(now) } else { used };
                self.ring.redraw(ui, |c| match used {
                    Some(used) if numbers => {
                        let tint = if used >= 0.7 { strain(used) } else { ink() };
                        let area = (0.0, 0.0, PILL, PILL);
                        c.text.draw(c.dc, &percent(used), PERCENT, area, &c.color(tint, 1.0)?)
                    }
                    Some(used) => ring(c, middle, 9.0, 3.2, used),
                    None => Ok(()),
                })
            }
            Form::Step => Ok(()),
            Form::Bar(_) => {
                for i in self.model.known() {
                    self.gauges[i].redraw(ui, |c| draw_gauge(c, self.numbers, i, &self.model.tools[i], now, &gauge(ui, self.numbers, i, &self.model.tools[i], now)?))?;
                }
                Ok(())
            }
            Form::Expanded if !self.asks.is_empty() => {
                let w = self.col.width;
                self.rows.redraw(ui, |c| draw_ask(c, &self.asks[0], self.asks.len(), self.typing, w))
            }
            Form::Expanded => match &self.news {
                Some(news) => self.banner.redraw(ui, |c| draw_news(c, news, self.preview, self.col.width)),
                None if self.reading.is_some() => self.rows.redraw(ui, |c| self.draw_reply(c)),
                None => self.rows.redraw(ui, |c| self.draw_rows(c, now)),
            },
        }
    }

    fn draw_rows(&self, c: &Canvas, now: i64) -> Result<()> {
        let w = self.col.width;
        for (row, i) in self.model.known().into_iter().enumerate() {
            let y = TOP + row as f32 * ROW;
            let tool = &self.model.tools[i];
            let wide = w - PAD * 2.0 - 136.0;
            c.text.draw(c.dc, &label(i), style(17.0, 620.0, Align::Left), (PAD + LARGE + 8.0, y + 13.0, wide - LARGE - 8.0, 24.0), &c.white(1.0)?)?;
            let resets = tool.limits.and_then(|l| l.short).filter(|l| l.resets > now);
            let resets = resets.map(|l| fill(tr("Resets {}"), &[("", &moment(l.resets, now))]));
            let busy = match tool.top() {
                Some(s) if s.phase == Phase::Waiting => Some((fill(tr("Needs you · {}"), &[("", &s.folder)]), ORANGE)),
                Some(s) if s.phase == Phase::Working => Some((fill(tr("Working · {}"), &[("", &s.folder)]), GREEN)),
                _ => None,
            };
            // Under what the tool is doing, when the limit starts over.
            let below = busy.as_ref().and(resets.clone());
            let (what, tint) = busy.unwrap_or_else(|| (idle(tool.limits.map(|l| l.at), resets, now), ink()));
            let alpha = if tint == ink() { 0.6 } else { 1.0 };
            c.text.draw(c.dc, &what, style(14.0, 500.0, Align::Left), (PAD, y + 36.0, wide, 20.0), &c.color(tint, alpha)?)?;
            if let Some(text) = below {
                c.text.draw(c.dc, &text, style(12.0, 500.0, Align::Left), (PAD, y + 55.0, wide, 18.0), &c.white(0.4)?)?;
            }
            let Some(limits) = tool.limits else { continue };
            dial(c, (w - PAD - 92.0, y + 34.0), limits.short, tr("5 h used"), now)?;
            dial(c, (w - PAD - 24.0, y + 34.0), limits.week, tr("Week used"), now)?;
        }
        for (i, (tool, s)) in self.model.list().into_iter().enumerate() {
            let y = self.list_top() + (i as f32 + 0.5) * LIST;
            let (what, tint) = match s.phase {
                Phase::Waiting => (tr("Needs you").into(), ORANGE),
                Phase::Working => (fill(tr("Working {}"), &[("", &span(now - s.began))]), GREEN),
                Phase::Done => (fill(tr("Finished {} ago"), &[("", &span(now - s.at))]), ink()),
                _ => (tr("Open").into(), ink()),
            };
            let alpha = if tint == ink() { 0.5 } else { 1.0 };
            c.disc((PAD + 5.0, y), 3.5, &c.color(tint, alpha)?);
            let (x, mid) = (PAD + 20.0, w - PAD - 150.0);
            let name = if s.folder.is_empty() { label(tool) } else { s.folder.clone() };
            // While it works on what was written here, that is below.
            let said = s.said.as_ref().filter(|_| matches!(s.phase, Phase::Working | Phase::Waiting));
            let up = if said.is_some() { 8.0 } else { 0.0 };
            c.text.draw(c.dc, &name, style(14.0, 600.0, Align::Left), (x, y - 11.0 - up, mid - x, 22.0), &c.white(0.95)?)?;
            if let Some(said) = said {
                c.text.draw(c.dc, &mine(said), style(12.0, 500.0, Align::Left), (x, y + 1.0, mid - x, 18.0), &c.white(0.55)?)?;
            }
            c.text.draw(c.dc, &what, style(12.5, 500.0, Align::Right), (mid, y - 11.0, 126.0, 22.0), &c.color(tint, alpha)?)?;
            let mark = if s.reply.is_some() { &icons::MORE } else { &icons::GO };
            tinted(c, mark, (w - PAD - 8.0, y), 16.0, ink(), 0.45)?;
        }
        Ok(())
    }

    fn draw_reply(&self, c: &Canvas) -> Result<()> {
        let Some((tool, s, reply, from)) = self.open_reply() else { return Ok(()) };
        let w = self.col.width;
        tinted(c, &icons::BACK, (PAD + 4.0, 30.0), 22.0, ink(), 0.8)?;
        tinted(c, &icons::GO, (w - PAD - 8.0, 30.0), 22.0, ink(), 0.8)?;
        let title = if self.failed { tr("That did not arrive. Try again").into() } else { format!("{} \u{b7} {}", label(tool), s.folder) };
        c.text.draw(c.dc, &title, style(15.0, 620.0, Align::Center), (PAD + 26.0, 19.0, w - PAD * 2.0 - 56.0, 22.0), &c.white(1.0)?)?;
        if let Some(said) = &s.said {
            c.text.draw(c.dc, &mine(said), style(13.0, 500.0, Align::Left), (PAD, HEAD - 3.0, w - PAD * 2.0, SAID), &c.white(0.5)?)?;
        }
        let (h, top) = (self.page(), self.text_top());
        c.text.page(c.dc, reply, BODY, (PAD, top, w - PAD * 2.0, h), from, &c.white(0.85)?)?;
        thumb(c, top, h, self.long, from, w)?;
        if self.hears(tool, s) {
            draft::draw(c, &self.draft, self.typing, tr("Reply"), !self.draft.empty(), (PAD, top + h + 12.0, w - PAD * 2.0))?;
        }
        Ok(())
    }
}

impl Ai {
    /// A press on a question. Always used up.
    fn pressed(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let Some(card) = self.asks.front_mut() else { return Ok(true) };
        match card.press(x, y, self.col.width) {
            Press::Pick(i) => {
                card.pick(i);
                // With only one to choose, that is the answer.
                if card.question().is_some_and(|q| !q.many) {
                    card.draft = Draft::default();
                    self.send(ui)?;
                }
            }
            Press::Write => self.typing = true,
            Press::Next => self.send(ui)?,
            Press::Nothing => {}
        }
        self.draw(ui)?;
        Ok(true)
    }

    fn place_mascots(&mut self, ui: &Ui) -> Result<()> {
        let (now, form, known) = (ai::now(), self.form, self.model.known());
        let front = self.model.front();
        let mut x = 0.0;
        for i in 0..TOOLS {
            let on = known.contains(&i);
            let tool = &self.model.tools[i];
            let telling = form == Form::Step;
            let busy = telling || tool.top().is_some_and(|s| s.phase == Phase::Working);
            // A sign takes its place when the tool needs or finished something.
            let phase = tool.top().and_then(|s| s.current(now));
            let sign = !telling && phase.is_some_and(|p| p != Phase::Working);
            let small = match form {
                Form::Bar(from) => Some((from + 4.0 + x + 14.0, PILL / 2.0)),
                Form::Compact if i == front => Some((left(COMPACT) + 1.0 + PILL / 2.0, PILL / 2.0)),
                Form::Wings(from, _) if i == front => Some((from + 1.0 + PILL / 2.0, PILL / 2.0)),
                Form::Step if i == self.told.0 => Some((left(self.size(form).0) + 1.0 + PILL / 2.0, PILL / 2.0)),
                _ => None,
            }
            .filter(|_| on);
            let tick = small.filter(|_| sign && phase == Some(Phase::Done));
            if let Some(at) = tick {
                self.ticks[i].place(ui, at)?;
            }
            self.ticks[i].show(ui, tick.is_some(), 120)?;
            let small = small.filter(|_| !sign);
            if let Some(at) = small {
                self.small[i].place(ui, at)?;
            }
            self.small[i].dim(!busy && limited(i) && tool.limits.is_none_or(|l| now - l.at > OLD))?;
            self.small[i].layer.show(ui, small.is_some())?;
            self.small[i].work(ui, small.is_some() && busy)?;
            let list = form == Form::Expanded && self.news.is_none() && self.asks.is_empty() && self.reading.is_none();
            let row = known.iter().position(|k| *k == i).filter(|_| list);
            if let Some(row) = row {
                self.large[i].place(ui, (self.col.from + PAD + LARGE / 2.0, TOP + row as f32 * ROW + 25.0))?;
            }
            self.large[i].layer.show(ui, row.is_some())?;
            self.large[i].work(ui, row.is_some() && busy)?;
            x += if on { self.widths[i] } else { 0.0 };
        }
        let news = self.news.as_ref().filter(|n| form == Form::Expanded && self.asks.is_empty() && !n.waiting);
        let place = news.map(|n| (n.tool, (self.col.from + PAD + 21.0, news_y(n))));
        for i in 0..TOOLS {
            self.hero[i].layer.show(ui, place.is_some_and(|p| p.0 == i))?;
        }
        if let Some((tool, at)) = place {
            if !self.cheered {
                self.cheered = true;
                self.hero[tool].place(ui, at)?;
                self.hero[tool].leave(ui, TURN)?;
                self.done.place(ui, at)?;
            }
        }
        self.done.show(ui, place.is_some(), TURN + 120)?;
        Ok(())
    }
}

impl Activity for Ai {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        for card in &mut self.asks {
            card.again(&ui.text, self.col.width, tallest(ui.scale))?;
        }
        self.draw_line(ui, true)?;
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        let w = self.col.width;
        match form {
            Form::Expanded if !self.asks.is_empty() => (w, self.asks[0].height()),
            Form::Expanded if self.news.as_ref().is_some_and(|n| n.reply.is_some()) => {
                let said = self.news.as_ref().is_some_and(|n| n.said.is_some());
                (w, 62.0 + self.preview as f32 * 19.0 + if said { SAID } else { 0.0 })
            }
            Form::Expanded if self.news.is_some() => (w, 84.0),
            Form::Expanded if self.reading.is_some() => {
                let field = self.open_reply().is_some_and(|(tool, s, ..)| self.hears(tool, s));
                (w, self.text_top() + self.page() + 20.0 + if field { FIELD + 8.0 } else { 0.0 })
            }
            Form::Expanded => {
                let list = self.model.list().len() as f32 * LIST;
                (w, self.list_top().max(TOP + ROW) + list + if list > 0.0 { 12.0 } else { TOP })
            }
            Form::Bar(_) => (10.0 + self.model.known().iter().map(|i| self.widths[*i]).sum::<f32>(), PILL),
            Form::Wings(from, to) => (to - from, PILL),
            Form::Step => (LINE_X + self.line_width + RING, PILL),
            _ => (COMPACT, PILL),
        }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        self.form = form;
        if form != Form::Expanded {
            self.reading = None;
        }
        self.draw(ui)?;
        let open = form == Form::Expanded;
        // The two ends of the small pill, wherever they are.
        let ends = match form {
            Form::Compact => Some((left(COMPACT), left(COMPACT) + COMPACT)),
            Form::Wings(from, to) => Some((from, to)),
            _ => None,
        };
        if let Some((from, to)) = ends {
            ui.spring_v3(&self.mark.visual, "Offset", ui.v3((from + 1.0, 0.0)))?;
            ui.spring_v3(&self.ring.visual, "Offset", ui.v3((to - PILL - 1.0, 0.0)))?;
        }
        self.mark.show(ui, ends.is_some())?;
        self.ring.show(ui, ends.is_some())?;
        self.line.show(ui, form == Form::Step)?;
        self.round.show(ui, form == Form::Step)?;
        let banner = self.news.is_some() && self.asks.is_empty();
        self.rows.show(ui, open && !banner)?;
        self.banner.show(ui, open && banner)?;
        let known = self.model.known();
        for (i, gauge) in self.gauges.iter().enumerate() {
            let on = known.contains(&i);
            let before: f32 = known.iter().filter(|k| **k < i).map(|k| self.widths[*k]).sum();
            let Form::Bar(x) = form else {
                gauge.show(ui, false)?;
                continue;
            };
            gauge.show(ui, on)?;
            gauge.visual.SetOffset(ui.v3((x + 4.0 + before, 0.0)))?;
        }
        Ok(())
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.col == col {
            return Ok(());
        }
        let resized = self.col.width != col.width;
        self.col = col;
        self.rows.resize(ui, (col.width, SHEET))?;
        self.banner.resize(ui, (col.width, 142.0))?;
        for layer in [&self.rows, &self.banner] {
            layer.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        }
        // The tick and its figure have to move too.
        self.cheered = false;
        self.done.again();
        if resized {
            // Text wraps anew.
            for card in &mut self.asks {
                card.measure(&ui.text, col.width, tallest(ui.scale))?;
            }
            if let Some(reply) = self.open_reply().map(|(_, _, reply, _)| reply.to_owned()) {
                self.long = ui.text.height(&reply, BODY, col.width - PAD * 2.0)?;
            }
        }
        self.draw(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        self.keys.iter().find(|k| k.held())
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        if what == Pointer::Up {
            return self.let_go(ui, x, y);
        }
        if what != Pointer::Down {
            return Ok(false);
        }
        let w = self.col.width;
        self.aim = None;
        self.held = None;
        if let Some(card) = self.asks.front() {
            let early = card.shown.is_none_or(|s| s.elapsed() < SETTLE);
            let top = card.height() - 16.0 - BUTTON;
            if y < ASK_TOP && x > w - PAD - 34.0 && !early {
                // The question stays open in the terminal.
                self.aim = Some(card.ask.pids.clone());
                return Ok(false);
            }
            if card.question().is_some() {
                return if early { Ok(true) } else { self.pressed(ui, x, y) };
            }
            if early || y < top || y > top + BUTTON || !(PAD..=w - PAD).contains(&x) {
                return Ok(true);
            }
            let allow = x > w / 2.0;
            if allow && !card.can_allow() {
                return Ok(true);
            }
            let area = keys(card, w)[allow as usize];
            self.held = Some((card.shown, allow));
            self.keys[allow as usize].press_on(ui, area)?;
            return Ok(true);
        }
        if self.news.is_some() {
            return Ok(false);
        }
        if let Some((tool, s, ..)) = self.open_reply() {
            if y < HEAD && x < w / 2.0 {
                self.reading = None;
                self.draw(ui)?;
                return Ok(true);
            }
            if y > self.text_top() + self.page() + 6.0 && self.hears(tool, s) {
                if draft::on_button(x, (PAD, w - PAD * 2.0)) && !self.draft.empty() {
                    self.send(ui)?;
                } else {
                    self.typing = true;
                    self.draw(ui)?;
                }
                return Ok(true);
            }
            // The arrow opens the window; the text itself does nothing.
            self.aim = Some(s.pids.clone());
            return Ok(y >= HEAD);
        }
        let row = ((y - self.list_top()) / LIST).floor();
        let list = self.model.list();
        let picked = (row >= 0.0).then(|| list.get(row as usize)).flatten();
        let picked = picked.map(|(tool, s)| (*tool, s.id.clone(), s.pids.clone(), s.reply.is_some()));
        match picked {
            Some((tool, id, _, true)) => {
                self.read(ui, tool, id)?;
                Ok(true)
            }
            Some((_, _, pids, false)) => {
                self.aim = Some(pids);
                Ok(false)
            }
            None => Ok(false),
        }
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        if let Some(card) = self.asks.front_mut() {
            let end = card.end();
            let to = (card.from + by).clamp(0.0, end);
            let moved = to != card.from;
            card.from = to;
            card.read |= to >= end - 1.0;
            if moved {
                self.draw(ui)?;
            }
            return Ok(moved);
        }
        let end = (self.long - self.page()).max(0.0);
        let Some((_, _, from)) = &mut self.reading else { return Ok(false) };
        let to = (*from + by).clamp(0.0, end);
        if to == *from {
            return Ok(false);
        }
        *from = to;
        self.draw(ui)?;
        Ok(true)
    }

    fn open(&self) {
        let pids = self.aim.as_ref().or(self.news.as_ref().map(|n| &n.pids)).or(self.model.top().map(|s| &s.pids));
        if let Some(pids) = pids {
            launch::focus_process(pids);
        }
    }
}

/// What the user wrote, as one line.
fn quote(text: &str) -> String {
    let line: Vec<&str> = text.split_whitespace().collect();
    // More than this never fits.
    format!("{YOU}{}", line.join(" ").chars().take(200).collect::<String>())
}

const YOU: &str = "You: ";

/// The same as the island's language puts it.
fn mine(said: &str) -> String {
    fill(tr("You: {}"), &[("", &said.strip_prefix(YOU).unwrap_or(said))])
}

/// A reply without its first line, if that only repeats what the user wrote, as
/// the hook asks for. The island shows that by itself.
fn unquote(reply: String) -> String {
    let (first, rest) = reply.split_once('\n').unwrap_or((&reply, ""));
    if first.starts_with(YOU) { rest.trim_start().into() } else { reply }
}

/// Height of the sign beside a piece of news.
fn news_y(news: &News) -> f32 {
    if news.reply.is_some() { 38.0 } else { 42.0 }
}

/// Says that a tool needs the user, where there is only room for that.
fn badge(c: &Canvas, at: (f32, f32), radius: f32) -> Result<()> {
    c.disc(at, radius, &c.color(ORANGE, 1.0)?);
    tinted(c, &icons::ALERT, at, radius * 1.7, (0.16, 0.08, 0.0), 1.0)
}

/// The mark of the tool that needs the user, with a badge on its corner.
fn needs_you(c: &Canvas, tool: usize, at: (f32, f32), size: f32) -> Result<()> {
    mascot::draw(c, tool, at, size, 1.0)?;
    let (corner, radius) = ((at.0 + size * 0.36, at.1 + size * 0.34), size * 0.25);
    // Keeps the two apart, as they are much the same colour.
    c.disc(corner, radius + 1.8, &c.color(crate::theme::inverse(), 0.75)?);
    badge(c, corner, radius)
}

fn draw_news(c: &Canvas, news: &News, lines: u32, width: f32) -> Result<()> {
    let title = if news.waiting { tr("needs your permission") } else { tr("finished") };
    if news.waiting {
        needs_you(c, news.tool, (PAD + 21.0, news_y(news)), HERO)?;
    }
    let (x, w) = (NEWS_X, width - NEWS_X - PAD);
    if let Some(reply) = &news.reply {
        let title = format!("{} \u{b7} {}", label(news.tool), news.folder);
        c.text.draw(c.dc, &title, style(15.0, 620.0, Align::Left), (x, 16.0, w, 24.0), &c.white(1.0)?)?;
        let mut top = 41.0;
        if let Some(said) = &news.said {
            c.text.draw(c.dc, &mine(said), style(13.0, 500.0, Align::Left), (x, 39.0, w, SAID), &c.white(0.5)?)?;
            top += SAID;
        }
        return c.text.wrap(c.dc, &reply.replace("\n\n", "\n"), BODY, (x, top, w, lines as f32 * 19.0), &c.white(0.7)?);
    }
    let title = format!("{} {title}", label(news.tool));
    c.text.draw(c.dc, &title, style(16.0, 620.0, Align::Left), (x, 19.0, w, 24.0), &c.white(1.0)?)?;
    c.text.draw(c.dc, &news.folder, style(14.0, 450.0, Align::Left), (x, 42.0, w, 20.0), &c.white(0.6)?)
}

/// Radius of the circle in the bar.
const DIAL: f32 = 7.5;
const GAUGE_NAME: Style = style(12.0, 500.0, Align::Left);
const GAUGE_NUMBER: Style = style(12.5, 640.0, Align::Left);
/// The number at the end of the small pill.
const PERCENT: Style = style(12.5, 650.0, Align::Center);

/// Percentage text, where it starts, and the width of the whole gauge.
fn gauge(ui: &Ui, numbers: bool, i: usize, tool: &Tool, now: i64) -> Result<(String, f32, f32)> {
    let number = match (numbers, tool.used(now)) {
        _ if !limited(i) => String::new(),
        (false, _) => String::new(),
        (_, None) => String::new(),
        (_, Some(u)) => percent(u),
    };
    let x = 27.0 + ui.text.width(&label(i), GAUGE_NAME)?.ceil() + 4.5;
    let wide = x + if !limited(i) { 0.0 } else if numbers { ui.text.width(&number, GAUGE_NUMBER)?.ceil() } else { DIAL * 2.0 + 4.0 } + 10.0;
    Ok((number, x, wide.min(GAUGE)))
}

/// Ring, short name and percentage.
fn draw_gauge(c: &Canvas, numbers: bool, i: usize, tool: &Tool, now: i64, (number, x, wide): &(String, f32, f32)) -> Result<()> {
    let at = (14.0, PILL / 2.0);
    let used = tool.used(now);
    let phase = tool.top().and_then(|s| s.current(now));
    let old = phase.is_none() && limited(i) && tool.limits.is_none_or(|l| now - l.at > OLD);
    match phase {
        Some(Phase::Waiting) => {
            badge(c, at, 8.5)?;
        }
        // The mark and the tick are layers of their own.
        _ => {}
    }
    let shade = if old { 0.6 } else { 1.0 };
    if !numbers && limited(i) {
        ring(c, (x + DIAL + 2.0, PILL / 2.0), DIAL, 3.2, used.unwrap_or(0.0))?;
    }
    let tint = used.filter(|u| *u >= 0.7).map_or(ink(), strain);
    c.text.draw(c.dc, &label(i), GAUGE_NAME, (27.0, 0.0, x - 30.0, PILL), &c.white(0.55 * shade)?)?;
    c.text.draw(c.dc, number, GAUGE_NUMBER, (*x, 0.0, wide - x, PILL), &c.color(tint, shade)?)
}

fn draw_ask(c: &Canvas, card: &Card, waiting: usize, typing: bool, width: f32) -> Result<()> {
    let ask = &card.ask;
    needs_you(c, ask.from, (PAD + 17.0, 34.0), 33.0)?;
    let (x, w) = (PAD + 46.0, width - PAD * 2.0 - 46.0 - 30.0);
    let more = if waiting > 1 { fill(tr(" · {} more"), &[("", &(waiting - 1))]) } else { String::new() };
    let title = format!("{} \u{b7} {}", label(ask.from), ask.folder);
    c.text.draw(c.dc, &title, style(15.0, 620.0, Align::Left), (x, 14.0, w, 22.0), &c.white(1.0)?)?;
    let what = match &ask.want {
        Want::Leave { plan: true, .. } => tr("Wants to start on this plan").into(),
        Want::Leave { tool, .. } => fill(tr("Wants to use {tool}"), &[("tool", &tool)]),
        Want::Choice(all) => {
            let about = card.question().map(|q| q.header.as_str()).filter(|h| !h.is_empty()).unwrap_or(tr("Has a question"));
            if all.len() > 1 { fill(tr("{about} · {} of {}"), &[("about", &about), ("", &card.answers.len()), ("", &all.len())]) } else { about.into() }
        }
    };
    c.text.draw(c.dc, &(what + &more), style(13.0, 500.0, Align::Left), (x, 35.0, w, 18.0), &c.color(ORANGE, 1.0)?)?;
    tinted(c, &icons::GO, (width - PAD - 8.0, 34.0), 22.0, ink(), 0.8)?;
    let (h, end) = (card.page(), card.end());
    let strips = strips(h, card.from > 0.5, card.from < end - 0.5);
    if card.rows.is_empty() {
        let text = sandbox_text(card.text());
        for &(at, high, strength) in &strips {
            let area = (PAD, ASK_TOP + at, width - PAD * 2.0, high);
            c.text.page(c.dc, &text, BODY, area, card.from + at, &c.white(0.92 * strength)?)?;
        }
    } else {
        c.within((0.0, ASK_TOP, width, h), |c| draw_rows(c, card, &strips, width))?;
    }
    thumb(c, ASK_TOP, h, end + h, card.from, width)?;
    if let Some(q) = card.question() {
        return draw_options(c, card, q, typing, width);
    }
    // The buttons lie on top of it.
    Ok(())
}

/// A box of height `h` as strips from the top: where each begins, how high it
/// is, and how strongly text is drawn in it. It gets weaker towards an edge that
/// has more of the text beyond it.
fn strips(h: f32, above: bool, below: bool) -> Vec<(f32, f32, f32)> {
    let step = FADE / STEPS as f32;
    let weak = |from_edge: usize| (from_edge + 1) as f32 / (STEPS + 1) as f32;
    let (top, bottom) = (if above { FADE } else { 0.0 }, if below { h - FADE } else { h });
    let mut all = vec![];
    if above {
        all.extend((0..STEPS).map(|i| (i as f32 * step, step, weak(i))));
    }
    all.push((top, bottom - top, 1.0));
    if below {
        all.extend((0..STEPS).map(|i| (bottom + i as f32 * step, step, weak(STEPS - 1 - i))));
    }
    all
}

/// The rows of a command that are on screen. Signs that a row goes on are drawn
/// as shapes, so that they cannot be taken for a part of it.
fn draw_rows(c: &Canvas, card: &Card, strips: &[(f32, f32, f32)], width: f32) -> Result<()> {
    let h = card.page();
    for row in card.rows.iter().filter(|r| r.top + r.high > card.from && r.top < card.from + h) {
        // Within the box, and on the card.
        let at = row.top - card.from;
        let middle = ASK_TOP + at + row.high / 2.0;
        for &(from, high, strength) in strips.iter().filter(|s| s.0 < at + row.high && s.0 + s.1 > at) {
            let brush = if row.kind == Kind::Notice { c.color(ORANGE, strength)? } else { c.white(0.92 * strength)? };
            c.text.page(c.dc, &row.text, BODY, (PAD + row.from(), ASK_TOP + from, WIDE, high), from - at, &brush)?;
        }
        let strength = strips.iter().find(|s| at + row.high / 2.0 < s.0 + s.1).or(strips.last()).map_or(1.0, |s| s.2);
        let sign = c.white(0.4 * strength)?;
        if row.kind == Kind::More {
            // Comes down from the row above and points at this one.
            let (x, tip) = (PAD + 2.5, PAD + 10.0);
            c.line((x, middle - 6.0), (x, middle), 1.4, &sign)?;
            c.line((x, middle), (tip, middle), 1.4, &sign)?;
            c.line((tip - 2.5, middle - 2.5), (tip, middle), 1.4, &sign)?;
            c.line((tip - 2.5, middle + 2.5), (tip, middle), 1.4, &sign)?;
        }
        if row.torn {
            // Goes down to the next row and back to the left.
            let (x, tip) = (width - PAD - 1.0, width - PAD - 8.5);
            c.line((x, middle - 6.0), (x, middle), 1.4, &sign)?;
            c.line((x, middle), (tip, middle), 1.4, &sign)?;
            c.line((tip + 2.5, middle - 2.5), (tip, middle), 1.4, &sign)?;
            c.line((tip + 2.5, middle + 2.5), (tip, middle), 1.4, &sign)?;
        }
    }
    Ok(())
}

/// Where deny and allow are.
fn keys(card: &Card, width: f32) -> [(f32, f32, f32, f32); 2] {
    let top = card.height() - 16.0 - BUTTON;
    let wide = (width - PAD * 2.0 - 10.0) / 2.0;
    [(PAD, top, wide, BUTTON), (PAD + wide + 10.0, top, wide, BUTTON)]
}

/// A finger is not exact, but it never gets as far as the other button.
fn lets_go_on(area: (f32, f32, f32, f32), allow: bool, width: f32, x: f32, y: f32) -> bool {
    let (left, top, wide, high) = area;
    (x > width / 2.0) == allow
        && (left - NEAR..=left + wide + NEAR).contains(&x)
        && (top - NEAR..=top + high + NEAR).contains(&y)
}

fn draw_options(c: &Canvas, card: &Card, q: &Question, typing: bool, width: f32) -> Result<()> {
    let wide = width - PAD * 2.0;
    for (i, (name, about)) in q.options.iter().enumerate() {
        let (y, tall) = (card.options() + i as f32 * OPTION, OPTION - 6.0);
        let on = card.answers.last().is_some_and(|a| a.picks.contains(&i));
        c.card((PAD, y, wide, tall), 12.0, &c.white(if on { 0.24 } else { 0.1 })?);
        let x = PAD + 14.0;
        // A mark on the right only where several can be chosen.
        let room = wide - 28.0 - if q.many { 28.0 } else { 0.0 };
        let (high, at) = if about.is_empty() { (tall, y) } else { (20.0, y + 3.0) };
        c.text.draw(c.dc, name, style(14.0, 600.0, Align::Left), (x, at, room, high), &c.white(1.0)?)?;
        if !about.is_empty() {
            c.text.draw(c.dc, about, style(12.0, 480.0, Align::Left), (x, y + 21.0, room, 16.0), &c.white(0.55)?)?;
        }
        if q.many {
            let at = (PAD + wide - 20.0, y + tall / 2.0);
            c.disc(at, 9.0, &c.white(if on { 0.95 } else { 0.14 })?);
            if on {
                tinted(c, &icons::CHECK, at, 13.0, crate::theme::inverse(), 1.0)?;
            }
        }
    }
    draft::draw(c, &card.draft, typing, tr("Something else"), card.answered(), (PAD, card.field(), wide))
}

/// Scroll position of a text `long` DIPs tall in a box of height `h`.
pub(super) fn thumb(c: &Canvas, top: f32, h: f32, long: f32, from: f32, width: f32) -> Result<()> {
    if long <= h {
        return Ok(());
    }
    let tall = (h * h / long).max(18.0);
    let y = top + (h - tall) * from / (long - h);
    c.line((width - 11.0, y + 1.5), (width - 11.0, y + tall - 1.5), 3.0, &c.white(0.3)?)
}

/// How much of a limit is used, as people read it.
fn percent(used: f32) -> String {
    format!("{:.0}%", used * 100.0)
}

/// One limit as a ring. A limit nothing is known about is left out.
fn dial(c: &Canvas, at: (f32, f32), limit: Option<Limit>, name: &str, now: i64) -> Result<()> {
    let Some(used) = limit.map(|l| l.now(now)) else { return Ok(()) };
    ring(c, at, 20.0, 5.0, used)?;
    let number = percent(used);
    // Three figures need a little less room each.
    let size = if number.len() > 3 { 11.0 } else { 12.5 };
    c.text.draw(c.dc, &number, style(size, 650.0, Align::Center), (at.0 - 20.0, at.1 - 10.0, 40.0, 20.0), &c.white(1.0)?)?;
    c.text.draw(c.dc, name, style(11.0, 550.0, Align::Center), (at.0 - 33.0, at.1 + 25.0, 66.0, 16.0), &c.white(0.5)?)
}

/// Colour for how full a limit is.
fn strain(used: f32) -> Rgb {
    if used >= 0.9 { RED } else if used >= 0.7 { ORANGE } else { GREEN }
}

fn ring(c: &Canvas, at: (f32, f32), radius: f32, pen: f32, used: f32) -> Result<()> {
    let tint = strain(used);
    c.arc(at, radius, pen, 1.0, &c.color(tint, 0.25)?)?;
    if used > 0.005 { c.arc(at, radius, pen, used, &c.color(tint, 1.0)?) } else { Ok(()) }
}

/// Whether a tool has limits to tell of. The others get no ring or number.
fn limited(tool: usize) -> bool {
    tool <= LOGGED
}

/// Tool name as the user knows it, taken from its own folder.
fn label(tool: usize) -> String {
    ai::name(ai::TOOLS[tool])
}

/// One of something for each tool.
fn each<T>(make: impl Fn(usize) -> Result<T>) -> Result<[T; TOOLS]> {
    Ok([make(0)?, make(1)?, make(2)?, make(3)?, make(4)?, make(5)?])
}

/// Short length of time, such as "45 s" or "2 h".
fn span(seconds: i64) -> String {
    match seconds.max(0) {
        s @ 0..60 => fill(tr("{s} s"), &[("s", &s)]),
        s @ 60..3600 => fill(tr("{} min"), &[("", &(s / 60))]),
        s => fill(tr("{} h"), &[("", &(s / 3600))]),
    }
}

/// What a tool at rest says: when its limit starts over, or how old the
/// figures are once that is worth knowing.
fn idle(read: Option<i64>, resets: Option<String>, now: i64) -> String {
    match read {
        None => tr("Ready").into(),
        Some(at) => resets.filter(|_| now - at <= STALE).unwrap_or_else(|| age(at, now)),
    }
}

fn age(at: i64, now: i64) -> String {
    match (now - at).max(0) / 60 {
        0 => tr("Updated just now").into(),
        m @ 1..60 => fill(tr("Updated {m} min ago"), &[("m", &m)]),
        m @ 60..1440 => fill(tr("Updated {} h ago"), &[("", &(m / 60))]),
        m => fill(tr("Updated {} d ago"), &[("", &(m / 1440))]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(session: &str, phase: Phase) -> Update {
        Update::Activity(ai::Activity { session: session.into(), phase, folder: "site".into(), pids: vec![], owner: None, mark: None, prompt: false,
            reply: (phase == Phase::Done).then(|| "ok".into()),
        })
    }

    #[test]
    fn announces_waiting_once_and_every_finished_turn() {
        let mut m = Model::default();
        assert_eq!(m.apply(0, act("a", Phase::Working), 0), None);
        assert!(m.apply(0, act("a", Phase::Waiting), 5).unwrap().waiting);
        assert_eq!(m.apply(0, act("a", Phase::Waiting), 6), None);
        m.apply(0, act("a", Phase::Working), 7);
        assert!(!m.apply(0, act("a", Phase::Done), 30).unwrap().waiting);
        assert_eq!(m.apply(0, act("a", Phase::Done), 33), None);
        // A new turn makes the old reply go away.
        assert_eq!(m.session(0, "a").unwrap().reply.as_deref(), Some("ok"));
        m.apply(0, act("a", Phase::Working), 34);
        assert_eq!(m.session(0, "a").unwrap().reply, None);
        assert_eq!(m.apply(1, act("b", Phase::Idle), 35), None);
    }

    #[test]
    fn what_was_written_here_stays_for_that_turn() {
        let mut m = Model::default();
        m.apply(0, act("a", Phase::Done), 0);
        let said = |m: &Model| m.session(0, "a").unwrap().said.clone();
        // As `send` leaves it.
        let s = &mut m.tools[0].sessions[0];
        (s.phase, s.said) = (Phase::Working, Some(quote(" fix\n it  please ")));
        m.apply(0, act("a", Phase::Working), 1);
        assert_eq!(said(&m).as_deref(), Some("You: fix it please"));
        let done = match act("a", Phase::Done) {
            Update::Activity(a) => Update::Activity(ai::Activity { reply: Some("You: fix it please\n\nDone.".into()), ..a }),
            u => u,
        };
        let news = m.apply(0, done, 2).unwrap();
        assert_eq!((news.said.as_deref(), news.reply.as_deref()), (Some("You: fix it please"), Some("Done.")));
        // The next turn was begun in the tool, whose prompts are not known here.
        m.apply(0, act("a", Phase::Working), 3);
        assert_eq!(said(&m), None);
        let own = match act("a", Phase::Done) {
            Update::Activity(a) => Update::Activity(ai::Activity { reply: Some("You: a script".into()), ..a }),
            u => u,
        };
        assert_eq!(m.apply(0, own, 4).unwrap().reply.as_deref(), Some("You: a script"));
    }

    #[test]
    fn sessions_stay_listed_until_they_close() {
        let mut m = Model::default();
        let owned = |id: &str, phase, owner| match act(id, phase) {
            Update::Activity(a) => Update::Activity(ai::Activity { owner: Some(owner), ..a }),
            u => u,
        };
        m.apply(0, owned("a", Phase::Done, 1), 0);
        m.apply(0, owned("b", Phase::Working, 2), 0);
        m.apply(1, act("c", Phase::Waiting), 0);
        let ids = |m: &Model| m.list().iter().map(|(_, s)| s.id.clone()).collect::<Vec<_>>();
        m.expire(LOST * 9, |_| true);
        assert_eq!(ids(&m), ["c", "b", "a"]);
        m.expire(LOST * 9, |pid| pid != 2);
        m.apply(1, act("c", Phase::Gone), 21);
        assert_eq!(ids(&m), ["a"]);
        // Finished long ago: listed, but the bar is calm.
        assert!(m.live(LINGER - 1) && !m.live(LINGER));
        // Without a known process, silence ends it.
        m.apply(1, act("d", Phase::Idle), 0);
        m.expire(LOST, |_| true);
        assert_eq!(ids(&m), ["a"]);
    }

    #[test]
    fn ring_shows_the_fullest_current_limit() {
        let mut m = Model::default();
        let limits = |used, resets| Update::Limits(Limits { short: Some(Limit { used, resets }), week: None, at: 0 });
        m.apply(0, limits(0.4, 100), 0);
        m.apply(1, limits(0.9, 50), 0);
        assert_eq!(m.fullest(10), Some(0.9));
        assert_eq!(m.fullest(60), Some(0.4));
        assert_eq!(m.known(), [0, 1]);
    }

    #[test]
    fn gauge_follows_the_short_limit() {
        let limit = |used, resets| Some(Limit { used, resets });
        let t = Tool { limits: Some(Limits { short: limit(0.9, 50), week: limit(0.4, 500), at: 0 }), sessions: vec![] };
        assert_eq!((t.used(10), t.used(60)), (Some(0.9), Some(0.0)));
        assert_eq!(Tool::default().used(0), None);
    }

    #[test]
    fn ages_read_naturally() {
        assert_eq!(age(100, 130), "Updated just now");
        assert_eq!(age(0, 60 * 5), "Updated 5 min ago");
        assert_eq!(age(0, 3600 * 30), "Updated 1 d ago");
    }

    #[test]
    fn a_limit_reads_as_a_percentage() {
        assert_eq!([percent(0.0), percent(0.424), percent(1.0)], ["0%", "42%", "100%"]);
    }

    #[test]
    fn old_figures_say_how_old_they_are() {
        let resets = || Some("Resets 9 PM".to_string());
        assert_eq!(idle(Some(1000), resets(), 1000), "Resets 9 PM");
        assert_eq!(idle(Some(1000), resets(), 1000 + STALE), "Resets 9 PM");
        assert_eq!(idle(Some(1000), resets(), 1000 + STALE + 60), "Updated 11 min ago");
        assert_eq!(idle(Some(1000), None, 1000), "Updated just now");
        assert_eq!(idle(None, None, 1000), "Ready");
    }

    fn card(want: Want) -> Card {
        let answers = if matches!(want, Want::Choice(_)) { vec![Answer::default()] } else { vec![] };
        Card {
            ask: Ask::sample(want), since: 0, shown: None, rows: vec![], ends: vec![20.0], long: 20.0, shows: 20.0, from: 0.0, read: true,
            answers, draft: Draft::default(),
        }
    }

    /// A screen with room for any card.
    const ROOMY: f32 = 1000.0;

    fn asked(many: bool) -> Question {
        let option = |name: &str| (name.to_string(), String::new());
        Question { text: "Which?".into(), header: String::new(), options: vec![option("Red"), option("Blue")], many }
    }

    #[test]
    fn presses_land_on_the_option_that_is_drawn_there() {
        let c = card(Want::Choice(vec![asked(false)]));
        let first = c.options();
        // On a card and on the whole of a wide panel.
        for w in [W, 652.0] {
            assert_eq!(c.press(w / 2.0, first + 1.0, w), Press::Pick(0));
            assert_eq!(c.press(w / 2.0, first + OPTION + 1.0, w), Press::Pick(1));
            // Between options, above them and beside them is nothing.
            for (x, y) in [(w / 2.0, first + OPTION - 2.0), (w / 2.0, first - 4.0), (4.0, first + 1.0)] {
                assert_eq!(c.press(x, y, w), Press::Nothing);
            }
            assert_eq!(c.press(PAD + 40.0, c.field() + 5.0, w), Press::Write);
            assert_eq!(c.press(w - PAD - 5.0, c.field() + 5.0, w), Press::Next);
        }
        let six = card(Want::Choice(vec![Question { options: vec![Default::default(); 6], ..asked(true) }]));
        assert!(six.around() + ASK_LEAST <= SHEET);
    }

    #[test]
    fn every_question_gets_its_own_answer() {
        let mut c = card(Want::Choice(vec![asked(true), asked(false)]));
        assert!(!c.answered());
        c.pick(1);
        c.pick(0);
        c.pick(1);
        assert!(c.answered() && !c.next() && !c.answered());
        c.draft.put(" green ");
        assert!(c.answered() && c.next());
        let want = [Answer { picks: vec![0], text: String::new() }, Answer { picks: vec![], text: "green".into() }];
        assert_eq!(c.answers, want);
    }

    #[test]
    fn a_question_is_never_simply_allowed() {
        assert!(!card(Want::Choice(vec![asked(false)])).can_allow());
        let leave = |whole| card(Want::Leave { tool: "Shell".into(), detail: "ls".into(), whole, plan: false, shell: true });
        assert!(leave(true).can_allow() && !leave(false).can_allow());
        assert_eq!(leave(true).press(W / 2.0, 100.0, W), Press::Nothing);
    }

    #[test]
    fn a_command_is_allowed_once_all_of_it_was_seen() {
        let on = Text::new(None).unwrap();
        let ask = |detail: &str, plan| {
            let mut c = card(Want::Leave { tool: "Bash".into(), detail: detail.into(), whole: true, plan, shell: !plan });
            c.measure(&on, W, ROOMY).unwrap();
            c
        };
        assert!(ask("ls; pwd", false).can_allow());
        // A dozen commands fit without scrolling.
        let dozen = ask(&"ls /tmp; ".repeat(12), false);
        assert!(dozen.can_allow() && dozen.page() == dozen.long);
        let mut long = ask(&"ls /tmp; ".repeat(20), false);
        assert!(!long.can_allow());
        // What counts is the height of what is drawn.
        let end = long.rows.last().map(|r| r.top + r.high);
        assert_eq!((long.rows.len(), Some(long.long)), (20, end));
        // The same text drawn again is still read, and no longer when it moved.
        (long.from, long.read) = (long.end(), true);
        long.again(&on, W, ROOMY).unwrap();
        assert!(long.can_allow() && long.from > 0.0);
        long.again(&on, W * 0.2, ROOMY).unwrap();
        assert!(!long.can_allow() && long.from == 0.0);
        // The island's own words are not a part of the command.
        let kinds: Vec<_> = ask("Outside the sandbox:\nls; pwd", false).rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [Kind::Notice, Kind::Start, Kind::Start]);
        // A plan wraps like any other text.
        let plan = ask("1. Build; test && ship", true);
        assert!(plan.rows.is_empty() && (plan.long - on.height(plan.text(), BODY, W - PAD * 2.0).unwrap()).abs() < 0.5);
    }

    #[test]
    fn a_long_text_is_never_cut_through_a_line() {
        let on = Text::new(None).unwrap();
        let khmer = "\u{1780}\u{17d2}\u{1781}\u{17b6}\u{179a} \u{4fee}\u{590d}\u{95ee}\u{9898}\n".repeat(40);
        let many = Question { text: khmer.clone(), options: vec![Default::default(); 6], ..asked(true) };
        let wants = [
            Want::Leave { tool: "Bash".into(), detail: "ls /tmp; ".repeat(40), whole: true, plan: false, shell: true },
            Want::Leave { tool: "Bash".into(), detail: khmer.clone(), whole: true, plan: false, shell: true },
            Want::Leave { tool: "Plan".into(), detail: khmer, whole: true, plan: true, shell: false },
            Want::Choice(vec![many]),
        ];
        // A large screen, and the lowest that an island is given.
        for (tallest, want) in [ROOMY, 360.0].into_iter().flat_map(|t| wants.iter().map(move |w| (t, w))) {
            let mut c = card(want.clone());
            c.measure(&on, W, tallest).unwrap();
            let line = |at: f32| c.ends.iter().any(|end| (end - at).abs() < 0.5);
            // It opens with whole lines, and ends with them and nothing left over.
            assert!(line(c.page()), "{}", c.page());
            assert!(c.end() > 0.0 && line(c.end()) && c.end() + c.page() >= c.long - 0.5);
            assert!(c.page() >= ASK_LEAST - 30.0 && c.page() <= ASK_MOST + 0.5 && c.height() <= SHEET);
            if c.question().is_none() {
                assert!(c.page() > 200.0 && c.height() <= tallest, "{}", c.height());
            }
        }
    }

    #[test]
    fn text_fades_only_towards_more_of_it() {
        for (above, below) in [(false, false), (true, false), (false, true), (true, true)] {
            let all = strips(120.0, above, below);
            // The strips cover the box, one after the other.
            let end = all.iter().fold(0.0, |top, &(from, high, _)| {
                assert!((from - top).abs() < 0.01 && high > 0.0);
                from + high
            });
            assert_eq!(end, 120.0);
            assert_eq!((all[0].2 < 0.5, all[all.len() - 1].2 < 0.5), (above, below));
            assert!(all.iter().any(|s| s.2 == 1.0));
        }
    }

    #[test]
    fn letting_go_beside_a_button_answers_nothing() {
        let (w, wide) = (400.0, (400.0 - PAD * 2.0 - 10.0) / 2.0);
        let (deny, allow) = ((PAD, 200.0, wide, BUTTON), (PAD + wide + 10.0, 200.0, wide, BUTTON));
        assert!(lets_go_on(deny, false, w, PAD + 5.0, 210.0) && lets_go_on(allow, true, w, w - PAD - 5.0, 210.0));
        // A little beside it is meant, but never the other button.
        assert!(lets_go_on(allow, true, w, w - PAD + 10.0, 190.0));
        assert!(!lets_go_on(allow, true, w, w / 2.0 - 1.0, 210.0) && !lets_go_on(deny, false, w, w / 2.0 + 1.0, 210.0));
        for (x, y) in [(300.0, 150.0), (300.0, 200.0 + BUTTON + 30.0), (w + 60.0, 210.0)] {
            assert!(!lets_go_on(allow, true, w, x, y), "{x} {y}");
        }
    }
}
