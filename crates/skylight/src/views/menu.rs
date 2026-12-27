//! Settings, opened with a right-click. The app decides what the rows are.

use super::parts::icon;
use super::{left, Activity, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::guide::Step;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::ui::{Canvas, Layer, Ui};
use windows::core::Result;

const PAD: f32 = 22.0;
const HEAD: f32 = 50.0;
const ROW: f32 = 42.0;
const FOOT: f32 = 14.0;
/// More rows than this scroll.
const SHOWN: usize = 8;
const GREEN: (f32, f32, f32) = (0.19, 0.82, 0.35);
const RED: (f32, f32, f32) = (1.0, 0.27, 0.23);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Main,
    /// Themes. In the window also colours, glass and the picture.
    Look,
    /// Only in the window, like the ones below it.
    Island,
    Focus,
    Keys,
    Music,
    Ai,
    Notices,
    Talk,
    General,
}

/// Settings that are a number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slide {
    Cover,
    Blur,
    Vivid,
    Edge,
    Shine,
    Round,
    Hue,
    Rich,
    Light,
    Low,
    Work,
    Rest,
}

/// Settings with a few values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    Style,
    Animations,
    Hide,
    Swipe,
    Memory,
    Font,
    NotchLayout,
    SplitLength,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Theme(usize),
    /// New value, and whether it was let go.
    Slide(Slide, u32, bool),
    Choose(Which, usize),
    /// Choose a background, or do without.
    Picture,
    NoPicture,
    /// A new shortcut, empty for none.
    Key(usize, String),
    /// Waits for keys, or stops waiting.
    Listen,
    Quiet,
    /// Opens the settings window.
    Window,
    Fullscreen,
    Edge,
    Alerts,
    Stretchy,
    Power,
    Devices,
    Page(Page),
    Focus,
    Hush,
    Wide,
    Idle,
    Lyrics,
    /// Show or leave out this AI tool.
    Tool(usize),
    /// Ask here before each command of the third tool.
    Commands,
    Replies,
    /// AI usage in the bar.
    Usage,
    Numbers,
    #[cfg_attr(not(windows), allow(dead_code))]
    Private,
    Keys,
    Calls,
    /// Connect or disconnect the voice chat app.
    Voice,
    /// Bring it to the front, where it asks for permission.
    ShowChat,
    /// Opens the page about it in the window.
    Chat,
    /// Show a step to an app of one's own there, or no longer.
    Guide(Step),
    Unguide,
    /// Take the ID of that app from the clipboard, or do without it.
    PasteApp,
    RemoveApp,
    /// Go where one is made, to the list of them, or to its page with the
    /// address it needs copied.
    CreateApp,
    Site,
    AppPage,
    Start,
    Quit,
    /// Where the system lets an app notify without a pop-up.
    #[cfg_attr(not(windows), allow(dead_code))]
    Popups,
    /// Notifications of this app.
    App(String),
    /// Open the app launcher.
    Launcher,
}

#[derive(Clone, Copy, PartialEq)]
pub enum End {
    Switch(bool),
    /// Leads to another page.
    More,
    /// A word on the right, such as "Start" or "On".
    Word(&'static str),
    Nothing,
}

pub struct Row {
    pub label: String,
    /// Small second line.
    pub note: String,
    pub end: End,
    pub pick: Option<Pick>,
}

impl Row {
    pub fn new(label: &str, end: End, pick: Pick) -> Self {
        Self { label: label.into(), note: String::new(), end, pick: Some(pick) }
    }

    pub fn note(mut self, note: String) -> Self {
        self.note = note;
        self
    }
}

pub struct Menu {
    pub page: Page,
    title: &'static str,
    rows: Vec<Row>,
    /// First row on screen, and scroll distance short of a full row.
    from: usize,
    rest: f32,
    /// Row under the pointer.
    over: Option<usize>,
    pick: Option<Pick>,
    card: Layer,
    /// Never shown; settings have no resting form.
    bubble: Layer,
}

impl Menu {
    pub fn new(ui: &Ui, main: &Shape) -> Result<Self> {
        let card = ui.layer((W, HEAD + ROW * SHOWN as f32 + FOOT), |_| Ok(()))?;
        card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&card.visual)?;
        let bubble = ui.layer((PILL, PILL), |_| Ok(()))?;
        Ok(Self {
            page: Page::Main, title: "", rows: vec![], from: 0, rest: 0.0, over: None, pick: None, card, bubble,
        })
    }

    pub fn remove(self, main: &Shape) -> Result<()> {
        main.content.Children()?.Remove(&self.card.visual)
    }

    pub fn fill(&mut self, ui: &Ui, page: Page, title: &'static str, rows: Vec<Row>) -> Result<()> {
        if page != self.page {
            self.from = 0;
            self.over = None;
            self.card.pulse(ui)?;
        }
        self.page = page;
        self.title = title;
        self.rows = rows;
        self.draw(ui)
    }

    /// What was clicked since the last call.
    pub fn take(&mut self) -> Option<Pick> {
        self.pick.take()
    }

    pub fn unhover(&mut self, ui: &Ui) -> Result<()> {
        if self.over.take().is_some() { self.draw(ui) } else { Ok(()) }
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let row = ((y - HEAD) / ROW).floor();
        let inside = row >= 0.0 && row < SHOWN as f32 && (0.0..=W).contains(&x);
        Some(self.from + row as usize).filter(|r| inside && *r < self.rows.len())
    }

    fn draw(&self, ui: &Ui) -> Result<()> {
        self.card.redraw(ui, |c| {
            let sub = self.page != Page::Main;
            if sub {
                icon(c, &icons::BACK, (PAD + 5.0, 28.0), 20.0, 0.7)?;
            }
            let x = if sub { PAD + 22.0 } else { PAD };
            c.text.draw(c.dc, self.title, style(17.0, 680.0, Align::Left), (x, 15.0, 250.0, 26.0), &c.white(1.0)?)?;
            for (i, row) in self.rows.iter().enumerate().skip(self.from).take(SHOWN) {
                self.draw_row(c, row, HEAD + (i - self.from) as f32 * ROW, self.over == Some(i))?;
            }
            Ok(())
        })
    }

    fn draw_row(&self, c: &Canvas, row: &Row, y: f32, over: bool) -> Result<()> {
        if over && row.pick.is_some() {
            c.pill((PAD - 12.0, y + 1.0, W - PAD * 2.0 + 24.0, ROW - 2.0), &c.white(0.1)?);
        }
        let middle = y + ROW / 2.0;
        let quit = row.pick == Some(Pick::Quit);
        let ink = if quit { c.color(RED, 1.0)? } else { c.white(if row.pick.is_some() { 1.0 } else { 0.5 })? };
        let w = W - PAD * 2.0 - if row.end == End::Nothing { 0.0 } else { 60.0 };
        let high = if row.note.is_empty() { ROW } else { 26.0 };
        c.text.draw(c.dc, &row.label, style(15.0, 500.0, Align::Left), (PAD, y, w, high), &ink)?;
        if !row.note.is_empty() {
            c.text.draw(c.dc, &row.note, style(11.5, 500.0, Align::Left), (PAD, y + 22.0, w, 16.0), &c.white(0.5)?)?;
        }
        match row.end {
            End::Switch(on) => {
                let (sw, sh) = (42.0, 25.0);
                let x = W - PAD - sw;
                c.pill((x, middle - sh / 2.0, sw, sh), &if on { c.color(GREEN, 1.0)? } else { c.white(0.22)? });
                let knob = if on { x + sw - sh / 2.0 } else { x + sh / 2.0 };
                c.disc((knob, middle), sh / 2.0 - 2.0, &c.white(1.0)?);
                Ok(())
            }
            End::More => icon(c, &icons::MORE, (W - PAD - 6.0, middle), 18.0, 0.45),
            End::Word(word) => {
                c.text.draw(c.dc, word, style(15.0, 600.0, Align::Right), (W - PAD - 80.0, y, 80.0, ROW), &c.white(0.55)?)
            }
            End::Nothing => Ok(()),
        }
    }
}

impl Activity for Menu {
    fn size(&self, _: Form) -> (f32, f32) {
        (W, HEAD + ROW * self.rows.len().clamp(1, SHOWN) as f32 + FOOT)
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        self.card.show(ui, form == Form::Expanded)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        let over = self.row_at(x, y);
        if over != self.over {
            self.over = over;
            self.draw(ui)?;
        }
        if what == Pointer::Down {
            self.pick = match over {
                Some(row) => self.rows[row].pick.clone(),
                None if y < HEAD && self.page != Page::Main => Some(Pick::Page(Page::Main)),
                None => None,
            };
        }
        Ok(true)
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let end = self.rows.len().saturating_sub(SHOWN);
        self.rest += by;
        let rows = (self.rest / ROW).trunc();
        self.rest -= rows * ROW;
        let to = (self.from as f32 + rows).clamp(0.0, end as f32) as usize;
        if to != self.from {
            self.from = to;
            self.over = None;
            self.draw(ui)?;
        }
        // Lists that fit leave the gesture free to hide the island.
        Ok(end > 0 && (to > 0 || by > 0.0) && (to < end || by < 0.0))
    }

    fn open(&self) {}
}
