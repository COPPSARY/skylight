//! Builds and tests started with the `sky` command.

use super::parts::tinted;
use super::tick::Tick;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::tr;
use crate::launch;
use crate::render::icons::{self, Icon};
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::apps::exe;
use crate::sources::run::Run;
use crate::ui::{Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::Result;

const PAD: f32 = 22.0;
const TALL: f32 = 84.0;
const COMPACT: f32 = 204.0;
/// A finished run stays this long.
const LINGER: Duration = Duration::from_secs(20);
type Rgb = (f32, f32, f32);
const BLUE: Rgb = (0.25, 0.61, 1.0);
const GREEN: Rgb = (0.19, 0.82, 0.35);
const RED: Rgb = (1.0, 0.27, 0.23);

struct Item {
    run: Run,
    /// Start, or the end once finished.
    at: Instant,
}

/// Newest last.
#[derive(Default)]
struct List(Vec<Item>);

impl List {
    fn apply(&mut self, run: Run, now: Instant) {
        self.0.retain(|i| i.run.id != run.id);
        self.0.push(Item { run, at: now });
    }

    fn expire(&mut self, now: Instant, open: impl Fn(u32) -> bool) {
        self.0.retain(|i| match i.run.code {
            Some(_) => now.duration_since(i.at) < LINGER,
            None => open(i.run.id),
        });
    }
}

pub struct Runs {
    /// Width of the open card.
    wide_card: f32,
    list: List,
    form: Form,
    card: Layer,
    pill: Layer,
    bubble: Layer,
    tick: Tick,
}

impl Runs {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let me = Self {
            wide_card: W,
            list: List::default(),
            form: Form::Hidden,
            card: ui.layer((W, TALL), |_| Ok(()))?,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            tick: Tick::new(ui, &main.content, 42.0, true)?,
        };
        me.tick.place(ui, (left(W) + PAD + 21.0, TALL / 2.0))?;
        for (layer, w) in [(&me.card, W), (&me.pill, COMPACT)] {
            layer.visual.SetOffset(ui.v3((left(w), 0.0)))?;
            main.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    /// True when this ends a run whose window is not in front.
    pub fn apply(&mut self, ui: &Ui, run: Run) -> Result<bool> {
        let news = run.code.is_some() && !launch::in_front(&run.pids);
        self.list.apply(run, Instant::now());
        self.draw(ui)?;
        Ok(news)
    }

    pub fn tick(&mut self, ui: &Ui) -> Result<()> {
        self.list.expire(Instant::now(), |pid| exe(pid).is_some());
        self.draw(ui)
    }

    pub fn live(&self) -> bool {
        !self.list.0.is_empty()
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        let passed = self.list.0.last().is_some_and(|i| i.run.code == Some(0));
        self.tick.show(ui, passed && self.form == Form::Expanded, 200)?;
        let Some(item) = self.list.0.last() else { return Ok(()) };
        let run = &item.run;
        let (glyph, tint, state): (&Icon, _, _) = match run.code {
            None => (&icons::PROMPT, BLUE, tr("Running")),
            Some(0) => (&icons::CHECK, GREEN, tr("Passed")),
            Some(_) => (&icons::CROSS, RED, tr("Failed")),
        };
        let seconds = if run.code.is_some() { run.seconds } else { item.at.elapsed().as_secs() };
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        let width = self.wide_card;
        match self.form {
            Form::Hidden | Form::Bar(_) | Form::Wings(..) | Form::Step => self.bubble.redraw(ui, |c| {
                let middle = (PILL / 2.0, PILL / 2.0);
                if !passed {
                    c.disc(middle, 12.0, &c.color(tint, 0.22)?);
                }
                tinted(c, glyph, middle, 17.0, tint, 1.0)
            }),
            Form::Compact => self.pill.redraw(ui, |c| {
                tinted(c, glyph, (PILL / 2.0 + 1.0, PILL / 2.0), 20.0, tint, 1.0)?;
                let area = (COMPACT - 74.0, 0.0, 60.0, PILL);
                c.text.draw(c.dc, &time, style(14.0, 600.0, Align::Right), area, &c.color(tint, 1.0)?)
            }),
            Form::Expanded => self.card.redraw(ui, |c| {
                let at = (PAD + 21.0, TALL / 2.0);
                // The tick is a layer of its own.
                if !passed {
                    c.disc(at, 21.0, &c.color(tint, 0.2)?);
                    tinted(c, glyph, at, 25.0, tint, 1.0)?;
                }
                let (x, w) = (PAD + 56.0, width - PAD * 2.0 - 56.0 - 64.0);
                c.text.draw(c.dc, &run.name, style(16.0, 620.0, Align::Left), (x, 19.0, w, 24.0), &c.white(1.0)?)?;
                let under = if run.folder.is_empty() { state.into() } else { format!("{state} \u{b7} {}", run.folder) };
                c.text.draw(c.dc, &under, style(14.0, 500.0, Align::Left), (x, 42.0, w, 20.0), &c.color(tint, 1.0)?)?;
                let area = (width - PAD - 70.0, 0.0, 70.0, TALL);
                c.text.draw(c.dc, &time, style(20.0, 600.0, Align::Right), area, &c.white(1.0)?)
            }),
        }
    }
}

impl Activity for Runs {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, TALL) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        self.form = form;
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide_card == col.width {
            return Ok(());
        }
        self.wide_card = col.width;
        self.card.resize(ui, (col.width, TALL))?;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.tick.place(ui, (col.from + PAD + 21.0, TALL / 2.0))?;
        self.draw(ui)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, _: &Ui, _: Pointer, _: f32, _: f32) -> Result<bool> {
        Ok(false)
    }

    fn open(&self) {
        if let Some(item) = self.list.0.last() {
            launch::focus_process(&item.run.pids);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: u32, code: Option<i32>) -> Run {
        Run { id, name: "cargo test".into(), folder: "site".into(), pids: vec![], code, seconds: 3 }
    }

    #[test]
    fn runs_replace_themselves_and_leave_after_a_while() {
        let (mut l, now) = (List::default(), Instant::now());
        l.apply(run(1, None), now);
        l.apply(run(2, None), now);
        l.apply(run(1, Some(0)), now);
        assert_eq!(l.0.iter().map(|i| i.run.id).collect::<Vec<_>>(), [2, 1]);
        l.expire(now + LINGER, |_| true);
        assert_eq!(l.0.len(), 1);
        // The command was killed and could not report.
        l.expire(now, |_| false);
        assert!(l.0.is_empty());
    }
}
