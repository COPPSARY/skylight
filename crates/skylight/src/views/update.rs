//! A newer version of this app: what it is, and whether to install it.

use super::{left, Activity, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use super::menu::Pick;
use super::Column;
use crate::i18n::{fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::update::{State, Version};
use crate::ui::{Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::Result;

const PAD: f32 = 22.0;
const ICON: f32 = 42.0;
const TEXT_X: f32 = PAD + ICON + 14.0;
const HEAD: f32 = 78.0;
const BUTTON: f32 = 36.0;
const TALL: f32 = HEAD + BUTTON + 16.0;
/// Clicks this soon were meant for something else.
const SETTLE: Duration = Duration::from_millis(500);

pub struct UpdateView {
    state: State,
    /// Whether this copy can be replaced, or the user has to do it.
    able: bool,
    shown: Option<Instant>,
    pick: Option<Pick>,
    /// Width of the open card.
    wide: f32,
    card: Layer,
    bubble: Layer,
}

/// Title, second line, and the word on the button if there is something to do.
fn words(state: State, able: bool) -> (String, String, Option<&'static str>) {
    let named = |text: &'static str, v: Version| fill(tr(text), &[("", &v)]);
    let own = Version::own();
    match state {
        State::Found(v) if able => (
            named("Skylight {} is available", v),
            named("You have {}. Your settings stay", own),
            Some(tr("Update")),
        ),
        State::Found(v) => (named("Skylight {} is available", v), named("You have {}", own), Some(tr("Open page"))),
        State::Loading(v) => {
            (named("Getting Skylight {}", v), tr("The island closes and opens again by itself").into(), None)
        }
        State::Failed(v) => (
            named("Skylight {} was not installed", v),
            tr("You can download it yourself instead").into(),
            Some(tr("Open page")),
        ),
        // Not shown, but every state says something.
        _ => (named("Skylight {}", own), tr("This is the newest version").into(), None),
    }
}

impl UpdateView {
    pub fn new(ui: &Ui, main: &Shape, state: State, able: bool) -> Result<Self> {
        let card = ui.layer((W, TALL), |_| Ok(()))?;
        card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&card.visual)?;
        let bubble = ui.layer((PILL, PILL), |_| Ok(()))?;
        let me = Self { state, able, shown: None, pick: None, wide: W, card, bubble };
        me.draw(ui)?;
        Ok(me)
    }

    pub fn set(&mut self, ui: &Ui, state: State) -> Result<()> {
        self.state = state;
        self.draw(ui)
    }

    /// What was pressed since the last call.
    pub fn take(&mut self) -> Option<Pick> {
        self.pick.take()
    }

    fn draw(&self, ui: &Ui) -> Result<()> {
        let (title, note, button) = words(self.state, self.able);
        let width = self.wide;
        self.card.redraw(ui, |c| {
            let at = (PAD + ICON / 2.0, HEAD / 2.0 + 1.0);
            c.disc(at, ICON / 2.0, &c.white(0.1)?);
            super::parts::icon(c, &icons::LOGO, at, 25.0, 0.95)?;
            let w = width - TEXT_X - PAD;
            c.text.draw(c.dc, &title, style(16.0, 620.0, Align::Left), (TEXT_X, 18.0, w, 24.0), &c.white(1.0)?)?;
            c.text.draw(c.dc, &note, style(14.0, 450.0, Align::Left), (TEXT_X, 41.0, w, 20.0), &c.white(0.6)?)?;
            let Some(button) = button else { return Ok(()) };
            let bold = style(14.5, 620.0, Align::Center);
            let [later, go] = halves(width);
            c.pill(later, &c.white(0.14)?);
            c.text.draw(c.dc, tr("Later"), bold, later, &c.white(1.0)?)?;
            c.pill(go, &c.white(0.95)?);
            c.text.draw(c.dc, button, bold, go, &c.color((0.0, 0.0, 0.0), 1.0)?)
        })
    }

    fn asks(&self) -> bool {
        words(self.state, self.able).2.is_some()
    }
}

/// Where the two buttons are.
fn halves(width: f32) -> [(f32, f32, f32, f32); 2] {
    let w = (width - PAD * 2.0 - 10.0) / 2.0;
    [(PAD, HEAD, w, BUTTON), (PAD + w + 10.0, HEAD, w, BUTTON)]
}

fn pressed(x: f32, y: f32, width: f32) -> Option<Pick> {
    let on = |(left, top, w, h): (f32, f32, f32, f32)| (left..=left + w).contains(&x) && (top..=top + h).contains(&y);
    let [later, go] = halves(width);
    if on(go) { Some(Pick::Update) } else { on(later).then_some(Pick::Later) }
}

impl Activity for UpdateView {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        match form {
            Form::Expanded => (self.wide, if self.asks() { TALL } else { HEAD }),
            _ => (126.0, PILL),
        }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let open = form == Form::Expanded;
        self.shown = if open { self.shown.or_else(|| Some(Instant::now())) } else { None };
        self.card.show(ui, open)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide == col.width {
            return Ok(());
        }
        self.wide = col.width;
        self.card.resize(ui, (col.width, TALL))?;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    /// Never detaches, but every activity has one.
    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    /// Only the buttons do something, so a stray click installs nothing.
    fn pointer(&mut self, _: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        if what == Pointer::Down && self.asks() && self.shown.is_some_and(|s| s.elapsed() >= SETTLE) {
            self.pick = pressed(x, y, self.wide);
        }
        Ok(what == Pointer::Down)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_buttons_do_something() {
        let middle = HEAD + BUTTON / 2.0;
        assert_eq!(pressed(W - PAD - 5.0, middle, W), Some(Pick::Update));
        assert_eq!(pressed(PAD + 5.0, middle, W), Some(Pick::Later));
        // On a wide bar the card is wider, and its buttons with it.
        assert_eq!(pressed(W + 80.0, middle, W + 120.0), Some(Pick::Update));
        assert_eq!(pressed(W + 80.0, middle, W), None);
        for (x, y) in [(W / 2.0, middle), (W / 2.0 + 20.0, 30.0), (5.0, middle), (W - PAD - 5.0, TALL - 4.0)] {
            assert_eq!(pressed(x, y, W), None);
        }
    }
}
