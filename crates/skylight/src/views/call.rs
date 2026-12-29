//! An app that is using the microphone: how long, mute, and its volume.

use super::parts::{tinted, Slider};
use super::menu::Pick;
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::guide::Stage;
use crate::i18n::tr;
use crate::launch;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::ai::now;
use crate::sources::apps::{app, stem};
use crate::sources::calls::{Call as Data, Mic};
use crate::sources::mixer::{sounds, Sound};
use crate::sources::voice;
use crate::ui::{Layer, Ui};
use windows::core::{Interface, Result};
use windows::UI::Composition::ContainerVisual;

const PAD: f32 = 22.0;
const TALL: f32 = 138.0;
/// Row below the rest, while the chat app is not connected.
const LINK_Y: f32 = 132.0;
const LINK_H: f32 = 38.0;
const OFFER: f32 = 188.0;
const COMPACT: f32 = 204.0;
pub const ICON: f32 = 42.0;
const TOP: f32 = 18.0;
/// Mute button: x, y, width, height.
const MUTE: (f32, f32, f32, f32) = (PAD, 82.0, 150.0, 38.0);
const LOUD: (f32, f32) = (196.0, 6.0);
const LOUD_Y: f32 = MUTE.1 + MUTE.3 / 2.0;
type Rgb = (f32, f32, f32);
const GREEN: Rgb = (0.19, 0.82, 0.35);
const BLUE: Rgb = (0.04, 0.52, 1.0);
const RED: Rgb = (1.0, 0.27, 0.23);
pub const AMBER: Rgb = (1.0, 0.7, 0.2);

pub struct Call {
    /// Width of the open card.
    wide_card: f32,
    data: Data,
    mic: Mic,
    sound: Option<Sound>,
    grab: bool,
    form: Form,
    /// Mute and connect.
    keys: [Bead; 2],
    from: f32,
    card: Layer,
    pill: Layer,
    bubble: Layer,
    loud: Slider,
    /// The app can tell who is talking, but is not connected.
    offer: bool,
    /// How connecting is going.
    stage: Stage,
    /// Width of the button for it, and whether it was pressed.
    wide: f32,
    pick: Option<Pick>,
}

impl Call {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape, data: Data, stage: Stage) -> Result<Self> {
        let card = ui.layer((W, OFFER), |_| Ok(()))?;
        let on: ContainerVisual = card.visual.cast()?;
        let mut me = Self {
            wide_card: W,
            mic: Mic::of(&data.path),
            offer: voice::is(&data.path) && stage != Stage::On,
            stage: Stage::On,
            wide: 0.0,
            pick: None,
            data,
            sound: None,
            grab: false,
            form: Form::Hidden,
            keys: [Bead::button(ui, &on, false)?, Bead::button(ui, &on, false)?],
            from: left(W),
            card,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            loud: Slider::new(ui, LOUD)?,
        };
        let put = main.content.Children()?;
        for (layer, w) in [(&me.card, W), (&me.pill, COMPACT)] {
            layer.visual.SetOffset(ui.v3((left(w), 0.0)))?;
            put.InsertAtTop(&layer.visual)?;
        }
        me.loud.root.SetOffset(ui.v3((left(W) + me.loud_x(), LOUD_Y - LOUD.1 / 2.0)))?;
        me.loud.root.SetOpacity(0.0)?;
        put.InsertAtTop(&me.loud.root)?;
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        me.follow(ui, stage)?;
        Ok(me)
    }

    /// The app, its processes, and since when.
    pub fn told(&self) -> (&str, &[u32], i64) {
        (&self.data.name, &self.data.pids, self.data.since)
    }

    pub fn remove(&self, main: &Shape, bubble: &Shape) -> Result<()> {
        let put = main.content.Children()?;
        put.Remove(&self.card.visual)?;
        put.Remove(&self.pill.visual)?;
        put.Remove(&self.loud.root)?;
        bubble.pinned.Children()?.Remove(&self.bubble.visual)
    }

    pub fn offers(&self) -> bool {
        self.offer
    }

    /// Connecting went on, worked, or did not.
    pub fn follow(&mut self, ui: &Ui, stage: Stage) -> Result<()> {
        if stage == self.stage {
            return Ok(());
        }
        self.offer = voice::is(&self.data.path) && stage != Stage::On;
        self.stage = stage;
        self.wide = ui.text.width(&self.stage.say().1.text, style(14.0, 640.0, Align::Center))? + 34.0;
        self.draw(ui)
    }

    /// What was pressed since the last call.
    pub fn take(&mut self) -> Option<Pick> {
        self.pick.take()
    }

    fn loud_x(&self) -> f32 {
        self.wide_card - PAD - LOUD.0
    }

    fn link(&self) -> (f32, f32, f32, f32) {
        (self.wide_card - PAD - self.wide, LINK_Y, self.wide, LINK_H)
    }

    /// False once the app is gone.
    pub fn tick(&mut self, ui: &Ui) -> Result<bool> {
        // The app may open the device a moment later, or change it.
        if !self.mic.found() {
            self.mic = Mic::of(&self.data.path);
        }
        self.draw(ui)?;
        Ok(self.data.pids.iter().any(|p| app(*p).as_ref() == Some(&self.data.path)))
    }

    /// Mute, and what to do about connecting.
    fn draw_keys(&mut self, ui: &Ui, muted: bool) -> Result<()> {
        let link = self.link();
        let [mute, pick] = &mut self.keys;
        if self.mic.found() {
            mute.write(ui, self.from, MUTE, |c| {
                if muted {
                    c.pill((0.0, 0.0, MUTE.2, MUTE.3), &c.white(0.95)?);
                }
                let ink = if muted { RED } else { crate::theme::ink() };
                tinted(c, if muted { &icons::MIC_OFF } else { &icons::MIC }, (38.0, MUTE.3 / 2.0), 20.0, ink, 1.0)?;
                c.text.draw(c.dc, tr("Mute"), style(15.0, 620.0, Align::Left), (54.0, 0.0, MUTE.2 - 60.0, MUTE.3), &c.color(ink, 1.0)?)
            })?;
        } else {
            mute.hide()?;
        }
        if !self.offer {
            return pick.hide();
        }
        let button = self.stage.say().1;
        pick.write(ui, self.from, link, |c| {
            let area = (0.0, 0.0, link.2, link.3);
            if button.main {
                c.pill(area, &c.color(BLUE, 1.0)?);
            }
            let ink = if button.main { c.color((1.0, 1.0, 1.0), 1.0)? } else { c.white(1.0)? };
            c.text.draw(c.dc, &button.text, style(14.0, 640.0, Align::Center), area, &ink)
        })
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        if self.form == Form::Expanded {
            let muted = self.mic.muted();
            self.draw_keys(ui, muted)?;
        }
        let muted = self.mic.muted();
        let (glyph, tint) = if muted { (&icons::MIC_OFF, RED) } else { (&icons::MIC, GREEN) };
        let long = (now() - self.data.since).max(0);
        let time = match long / 3600 {
            0 => format!("{}:{:02}", long / 60, long % 60),
            h => format!("{h}:{:02}:{:02}", long / 60 % 60, long % 60),
        };
        match self.form {
            Form::Hidden | Form::Bar(_) | Form::Wings(..) | Form::Step => {
                self.bubble.redraw(ui, |c| tinted(c, glyph, (PILL / 2.0, PILL / 2.0), 20.0, tint, 1.0))
            }
            Form::Compact => self.pill.redraw(ui, |c| {
                tinted(c, glyph, (PILL / 2.0 + 1.0, PILL / 2.0), 20.0, tint, 1.0)?;
                let area = (COMPACT - 84.0, 0.0, 70.0, PILL);
                c.text.draw(c.dc, &time, style(14.0, 600.0, Align::Right), area, &c.color(tint, 1.0)?)
            }),
            Form::Expanded => self.card.redraw(ui, |c| {
                let at = (PAD + ICON / 2.0, TOP + ICON / 2.0);
                match &self.data.icon {
                    Some(i) => ui.gpu.rounded(c.dc, &i.pixels, i.side, at, ICON, 10.0)?,
                    None => tinted(c, glyph, at, 28.0, tint, 1.0)?,
                }
                let (x, w) = (PAD + ICON + 14.0, self.wide_card - PAD * 2.0 - ICON - 14.0 - 80.0);
                c.text.draw(c.dc, &self.data.name, style(16.0, 620.0, Align::Left), (x, TOP, w, 24.0), &c.white(1.0)?)?;
                let what = if muted { tr("Microphone off") } else { tr("Microphone on") };
                c.text.draw(c.dc, what, style(14.0, 500.0, Align::Left), (x, TOP + 22.0, w, 20.0), &c.color(tint, 1.0)?)?;
                let area = (self.wide_card - PAD - 90.0, TOP, 90.0, ICON);
                c.text.draw(c.dc, &time, style(20.0, 600.0, Align::Right), area, &c.white(1.0)?)?;
                if self.offer {
                    let text = self.stage.say().0;
                    let mut x = PAD;
                    if self.stage.trouble().is_some() {
                        c.disc((x + 9.0, LINK_Y + LINK_H / 2.0), 9.0, &c.color(AMBER, 1.0)?);
                        tinted(c, &icons::ALERT, (x + 9.0, LINK_Y + LINK_H / 2.0), 15.0, (0.0, 0.0, 0.0), 1.0)?;
                        x += 26.0;
                    }
                    let area = self.link();
                    let room = area.0 - x - 10.0;
                    c.text.draw(c.dc, &text, style(14.0, 540.0, Align::Left), (x, LINK_Y, room, LINK_H), &c.white(0.85)?)?;
                }
                if self.sound.is_some() {
                    tinted(c, &icons::SPEAKER, (self.loud_x() - 18.0, LOUD_Y), 20.0, crate::theme::ink(), 0.6)?;
                }
                Ok(())
            }),
        }
    }
}

impl Activity for Call {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, if self.offer { OFFER } else { TALL }) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let open = form == Form::Expanded;
        if open && self.form != form {
            let mine = stem(&self.data.path);
            self.sound = sounds().into_iter().find(|s| s.stem == mine);
            if let Some(s) = &self.sound {
                self.loud.set(ui, s.volume)?;
            }
        }
        self.form = form;
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, open)?;
        let loud = open && self.sound.is_some();
        ui.ease(&self.loud.root, "Opacity", if loud { 1.0 } else { 0.0 }, if loud { 320 } else { 120 })
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide_card == col.width {
            return Ok(());
        }
        self.wide_card = col.width;
        self.from = col.from;
        self.card.resize(ui, (col.width, OFFER))?;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.loud.root.SetOffset(ui.v3((col.from + self.loud_x(), LOUD_Y - LOUD.1 / 2.0)))?;
        self.draw(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        self.keys.iter().find(|k| k.held())
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        if what == Pointer::Down {
            self.grab = self.sound.is_some() && x >= self.loud_x() - 10.0 && (y - LOUD_Y).abs() <= 14.0;
            if self.grab {
                self.loud.hold(ui, true)?;
            }
            if self.offer && (LINK_Y..=LINK_Y + LINK_H).contains(&y) {
                // Beside the button nothing happens, not even a jump elsewhere.
                let area = self.link();
                if (area.0..=area.0 + area.2).contains(&x) {
                    self.keys[1].press_on(ui, area)?;
                    self.pick = Some(self.stage.say().1.pick);
                }
                return Ok(true);
            }
            let (bx, by, bw, bh) = MUTE;
            if self.mic.found() && (bx..=bx + bw).contains(&x) && (by..=by + bh).contains(&y) {
                self.keys[0].press_on(ui, MUTE)?;
                let on = !self.mic.muted();
                self.mic.mute(on);
                self.draw(ui)?;
                return Ok(true);
            }
        }
        let from = self.loud_x();
        if let Some(sound) = self.sound.as_mut().filter(|_| self.grab) {
            let to = ((x - from) / LOUD.0).clamp(0.0, 1.0);
            self.loud.set(ui, to)?;
            sound.set(to);
            self.grab = what != Pointer::Up;
            if !self.grab {
                self.loud.hold(ui, false)?;
            }
            return Ok(true);
        }
        // Only the app itself leads to its window, not a missed button.
        Ok(y > TOP + ICON)
    }

    fn open(&self) {
        launch::focus_process(&self.data.pids);
    }
}
