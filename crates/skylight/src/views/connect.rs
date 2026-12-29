//! Ask before adding entries to the AI tools' settings.

use super::{left, Activity, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::connect::Pending;
use crate::i18n::{fill, tr};
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::ai;
use crate::ui::{Layer, Ui};
use windows::core::Result;

const PAD: f32 = 22.0;
const WIDTH: f32 = W - 2.0 * PAD;
const BUTTON: f32 = 38.0;
const HALF: f32 = (WIDTH - 12.0) / 2.0;
const ABOUT: &str = "Skylight will save a copy of each settings file it changes, then add a few entries so usage and questions appear on the island.";

fn question(pending: &[Pending]) -> String {
    let names: Vec<_> = pending.iter().map(|p| ai::name(ai::TOOLS[p.tool])).collect();
    match &names[..] {
        [a, b, c, d, e, f] => fill(tr("Connect to {}, {}, {}, {}, {}, and {}?"), &[("", a), ("", b), ("", c), ("", d), ("", e), ("", f)]),
        [a, b, c, d, e] => fill(tr("Connect to {}, {}, {}, {}, and {}?"), &[("", a), ("", b), ("", c), ("", d), ("", e)]),
        [a, b, c, d] => fill(tr("Connect to {}, {}, {}, and {}?"), &[("", a), ("", b), ("", c), ("", d)]),
        [a, b, c] => fill(tr("Connect to {}, {}, and {}?"), &[("", a), ("", b), ("", c)]),
        [a, b] => fill(tr("Connect to {} and {}?"), &[("", a), ("", b)]),
        _ => fill(tr("Connect to {}?"), &[("", &names.join(", "))]),
    }
}

fn buttons(y: f32) -> [(f32, f32, f32, f32); 2] {
    [(PAD, y, HALF, BUTTON), (W - PAD - HALF, y, HALF, BUTTON)]
}

/// Only the two pills count, including their round ends.
fn hit(top: f32, x: f32, y: f32) -> Option<bool> {
    let r = BUTTON / 2.0;
    let inside = |(left, _, width, _)| {
        let centre = x.clamp(left + r, left + width - r);
        (x - centre).hypot(y - top - r) <= r
    };
    buttons(top).into_iter().position(inside).map(|i| i == 1)
}

pub struct Connect {
    card: Layer,
    bubble: Layer,
    top: f32,
    pressed: Option<bool>,
    choice: Option<bool>,
}

impl Connect {
    pub fn new(ui: &Ui, main: &Shape) -> Result<Self> {
        let card = ui.layer((W, PILL), |_| Ok(()))?;
        card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&card.visual)?;
        Ok(Self { card, bubble: ui.layer((PILL, PILL), |_| Ok(()))?, top: 0.0, pressed: None, choice: None })
    }

    pub fn remove(self, main: &Shape) -> Result<()> {
        main.content.Children()?.Remove(&self.card.visual)
    }

    pub fn fill(&mut self, ui: &Ui, pending: &[Pending]) -> Result<()> {
        let title = question(pending);
        let mut text = tr(ABOUT).to_string();
        for why in pending.iter().filter_map(|p| p.trouble.as_ref()) {
            text.push('\n');
            text.push_str(why);
        }
        let head = style(17.0, 640.0, Align::Left);
        let body = style(14.0, 480.0, Align::Left);
        let h = ui.text.height(&title, head, WIDTH)?.ceil() + 1.0;
        let y = PAD + h + 6.0;
        let high = ui.text.height(&text, body, WIDTH)?.ceil() + 1.0;
        self.top = y + high + 16.0;
        self.pressed = None;
        self.card.resize(ui, self.size(Form::Expanded))?;
        self.card.redraw(ui, |c| {
            c.text.wrap(c.dc, &title, head, (PAD, PAD, WIDTH, h), &c.white(1.0)?)?;
            c.text.wrap(c.dc, &text, body, (PAD, y, WIDTH, high), &c.white(0.8)?)?;
            let [later, yes] = buttons(self.top);
            let label = style(15.0, 620.0, Align::Center);
            c.pill(later, &c.white(0.14)?);
            c.text.draw(c.dc, tr("Not now"), label, later, &c.white(1.0)?)?;
            c.pill(yes, &c.white(1.0)?);
            c.text.draw(c.dc, tr("Connect"), label, yes, &c.color(crate::theme::inverse(), 1.0)?)
        })
    }

    pub fn take(&mut self) -> Option<bool> {
        self.choice.take()
    }
}

impl Activity for Connect {
    fn size(&self, _: Form) -> (f32, f32) {
        (W, self.top + BUTTON + PAD)
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        if form != Form::Expanded {
            self.pressed = None;
        }
        self.card.show(ui, form == Form::Expanded)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, _: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        let at = hit(self.top, x, y);
        match what {
            Pointer::Down => self.pressed = at,
            Pointer::Move if self.pressed != at => self.pressed = None,
            Pointer::Move => {}
            Pointer::Up => self.choice = self.pressed.take().filter(|pick| Some(*pick) == at),
        }
        Ok(at.is_some())
    }

    fn repaint(&mut self, _: &Ui) -> Result<()> {
        // The app fills it again, as only it knows what is asked.
        Ok(())
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_or_more_tools_are_listed_with_and() {
        let pending = |n| (0..n).map(|tool| Pending { tool, trouble: None }).collect::<Vec<_>>();
        assert_eq!(question(&pending(5)), "Connect to Claude, Codex, Antigravity, OpenCode, and Cursor?");
        assert_eq!(question(&pending(6)), "Connect to Claude, Codex, Antigravity, OpenCode, Cursor, and Grok?");
    }

    #[test]
    fn only_the_buttons_answer() {
        let top = 104.0;
        let y = top + BUTTON / 2.0;
        assert_eq!(hit(top, W / 4.0, y), Some(false));
        assert_eq!(hit(top, W * 0.75, y), Some(true));
        for (x, y) in [(W / 2.0, y), (W - PAD, top), (W - PAD + 1.0, y), (W * 0.75, top - 1.0)] {
            assert_eq!(hit(top, x, y), None);
        }
    }
}
