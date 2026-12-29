//! Charger, battery, power mode, special keys, Bluetooth devices and what the
//! apps of plugins tell, each with a short animation. The compositor runs all of them.

use super::ai::{thumb, BODY};
use super::device::{ring, Card};
use super::parts::{color, tinted};
use super::touch::pop;
use super::{left, Activity, Form, Pointer, PILL};
use crate::i18n::{fill, tr, tr_ctx};
use crate::launch::Place;
use crate::render::icons::{self, Icon};
use crate::render::text::{style, Align, Style};
use crate::shape::Shape;
use crate::sources::bluetooth::Device;
use crate::sources::alert::Alert;
use crate::sources::github::{self, AlertKind, PrAlert, ReviewState};
use crate::sources::plugins;
use crate::sources::power::{Change, TOGETHER};
use crate::sources::switches::Change as Switch;
use crate::ui::{ms, Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result, HSTRING};
use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::*;

pub(super) type Rgb = (f32, f32, f32);
pub(super) const GREEN: Rgb = (0.19, 0.82, 0.35);
const YELLOW: Rgb = (1.0, 0.84, 0.04);
pub(super) const RED: Rgb = (1.0, 0.27, 0.23);
const BLUE: Rgb = (0.25, 0.61, 1.0);
const PURPLE: Rgb = (0.68, 0.44, 0.98);
const GREY: Rgb = (0.62, 0.62, 0.66);

const WIDE: f32 = 360.0;
const GH_WIDE: f32 = 420.0;
const TALL: f32 = 78.0;
/// The charger only stretches the pill, like on a phone.
const SLIM: (f32, f32) = (300.0, PILL + 4.0);
/// With a second thing on it.
const SLIM_MORE: f32 = 360.0;
/// Where the words of the thin pill start, after its icon.
const AFTER: f32 = PAD + 22.0;
const NAME: Style = style(15.0, 620.0, Align::Left);
const STATE: Style = style(14.0, 500.0, Align::Right);
/// What a special key did says the least, and is gone the soonest.
const GLIMPSE: Duration = Duration::from_millis(1400);
/// An alert of an app with more letters than this gets a card.
const SHORT: usize = 34;
/// The bar that shows a level other than the battery's.
const BAR: (f32, f32) = (76.0, 5.0);
const PAD: f32 = 20.0;
const SIGN: f32 = 44.0;
/// Where a long text starts, and how much of it is seen at once.
const TOP: f32 = 72.0;
const READ: f32 = 230.0;
/// Inside of the drawn battery.
const CELL: (f32, f32) = (21.0, 9.0);

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Power(Change),
    /// What a special key of the keyboard changed.
    Switch(Switch),
    Device(Device),
    /// The same with made-up levels, to show what it looks like.
    Example(Device),
    /// Told by the app of a plugin.
    App(Alert),
    /// GitHub pull request notification.
    GitHub(PrAlert),
}

/// How a message looks.
struct Look {
    title: String,
    note: String,
    icon: &'static Icon,
    tint: Rgb,
    level: Option<u8>,
    bar: Option<u8>,
    slim: bool,
}

fn github_note(alert: &PrAlert) -> String {
    let repo = github::sanitize_text(&alert.repo, 120);
    let title = github::sanitize_text(&alert.title, 160);
    let head = match (!repo.is_empty(), alert.number > 0) {
        (true, true) => format!("{repo} #{}", alert.number),
        (true, false) => repo,
        (false, true) => format!("PR #{}", alert.number),
        (false, false) => String::new(),
    };
    match (!head.is_empty(), !title.is_empty()) {
        (true, true) => format!("{head} \u{b7} {title}"),
        (true, false) => head,
        (false, true) => title,
        (false, false) => tr("Pull request").into(),
    }
}

fn github_look(alert: &PrAlert) -> Look {
    let (title, icon, tint) = match &alert.kind {
        AlertKind::CheckPassed { name, .. } => {
            let name = github::sanitize_text(name, 80);
            let title = if name.is_empty() {
                tr("Check passed").into()
            } else {
                fill(tr("{name} passed"), &[("name", &name.as_str())])
            };
            (title, &icons::CHECK, GREEN)
        }
        AlertKind::CheckFailed { name, .. } => {
            let name = github::sanitize_text(name, 80);
            let title = if name.is_empty() {
                tr("Check failed").into()
            } else {
                fill(tr("{name} failed"), &[("name", &name.as_str())])
            };
            (title, &icons::CROSS, RED)
        }
        AlertKind::ReviewRequested => (tr("Review requested").into(), &icons::BELL, BLUE),
        AlertKind::ReviewRequestRemoved => (tr("Review request removed").into(), &icons::BELL, GREY),
        AlertKind::ReviewSubmitted { reviewer, state } => {
            let (icon, tint, fallback) = match state {
                ReviewState::Approved => (&icons::CHECK, GREEN, tr("Approved")),
                ReviewState::ChangesRequested => (&icons::ALERT, RED, tr("Changes requested")),
                ReviewState::Commented => (&icons::QUOTE, BLUE, tr("Commented")),
                ReviewState::Dismissed => (&icons::QUOTE, GREY, tr("Review dismissed")),
                ReviewState::Pending | ReviewState::Unknown(_) => (&icons::QUOTE, BLUE, tr("Reviewed")),
            };
            let title = match reviewer
                .as_deref()
                .map(|s| github::sanitize_text(s, 64))
                .filter(|s| !s.is_empty())
            {
                Some(who) => {
                    let said = match state {
                        ReviewState::Approved => tr("{who} approved"),
                        ReviewState::ChangesRequested => tr("{who} requested changes"),
                        ReviewState::Commented => tr("{who} commented"),
                        ReviewState::Dismissed => tr("{who} dismissed a review"),
                        ReviewState::Pending | ReviewState::Unknown(_) => tr("{who} reviewed"),
                    };
                    fill(said, &[("who", &who.as_str())])
                }
                None => fallback.into(),
            };
            (title, icon, tint)
        }
        AlertKind::Merged => (tr("Pull request merged").into(), &icons::GO, PURPLE),
    };
    Look {
        title,
        note: github_note(alert),
        icon,
        tint,
        level: None,
        bar: None,
        slim: false,
    }
}

impl Status {
    fn device(&self) -> Option<&Device> {
        match self {
            Self::Device(d) | Self::Example(d) => Some(d),
            _ => None,
        }
    }

    fn charger(&self) -> bool {
        matches!(self, Self::Power(Change::Plugged(_) | Change::Unplugged(_)))
    }

    /// What an app did because of the charger.
    fn follows(&self) -> Option<&str> {
        match self {
            Self::App(a) if a.about == "power" => Some(&a.text),
            _ => None,
        }
    }

    fn look(&self) -> Look {
        let look = |title: &str, note: &str, icon, tint| {
            Look { title: title.into(), note: note.into(), icon, tint, level: None, bar: None, slim: false }
        };
        match self {
            Self::Power(Change::Plugged(level)) => {
                let full = *level >= 100;
                Look { level: Some(*level), slim: true, ..look(if full { tr("Charged") } else { tr("Charging") }, "", &icons::BOLT, GREEN) }
            }
            Self::Power(Change::Unplugged(level)) => {
                Look { level: Some(*level), slim: true, ..look(tr("On battery"), "", &icons::BOLT, GREY) }
            }
            Self::Power(Change::Low(level)) => {
                Look { level: Some(*level), ..look(tr("Low battery"), &fill(tr("{level}% left. Plug in soon"), &[("level", &level)]), &icons::BOLT, RED) }
            }
            Self::Power(Change::Saver(true)) => {
                let saving = if cfg!(windows) {
                    tr("On. Windows is saving battery")
                } else if cfg!(target_os = "macos") {
                    tr("On. Your Mac is saving battery")
                } else {
                    tr("On. Saving battery")
                };
                look(tr("Energy saver"), saving, &icons::LEAF, YELLOW)
            },
            Self::Power(Change::Saver(false)) => look(tr("Energy saver"), tr_ctx("Off", "saver"), &icons::LEAF, GREY),
            Self::Power(Change::Mode(name)) => {
                let tint = match *name {
                    "Best efficiency" => GREEN,
                    "Best performance" => RED,
                    _ => BLUE,
                };
                look(tr("Power mode"), tr(name), &icons::GAUGE, tint)
            }
            Self::Switch(switch) => {
                let ink = crate::theme::ink();
                let (now, bar) = match switch {
                    Switch::Lock(key, true) => (look(key, tr("On"), &icons::LOCK, ink), None),
                    Switch::Lock(key, false) => (look(key, tr("Off"), &icons::UNLOCK, GREY), None),
                    Switch::Mic(true) => (look(tr("Microphone"), tr("Muted"), &icons::MIC_OFF, RED), None),
                    Switch::Mic(false) => (look(tr("Microphone"), tr("On"), &icons::MIC, ink), None),
                    Switch::Sound(_, true) => (look(tr("Volume"), tr("Muted"), &icons::SPEAKER_OFF, GREY), None),
                    Switch::Sound(level, false) => (look(tr("Volume"), "", &icons::SPEAKER, ink), Some(*level)),
                    Switch::Light(level) => (look(tr("Brightness"), "", &icons::SUN, ink), Some(*level)),
                    Switch::Language(name, layout) => (look(name, layout, &icons::KEYBOARD, ink), None),
                };
                Look { slim: true, bar, ..now }
            }
            // Has a card of its own.
            Self::Device(d) | Self::Example(d) => look(&d.name, "", &icons::BLUETOOTH, BLUE),
            Self::App(a) => {
                let slim = a.long.is_empty() && a.title.chars().count() + a.text.chars().count() <= SHORT;
                let tint = a.tint.map_or(crate::theme::ink(), super::plugin::light);
                Look { bar: a.level.filter(|_| slim || !a.long.is_empty()), slim, ..look(&a.title, &a.text, super::plugin::glyph(&a.icon), tint) }
            }
            Self::GitHub(alert) => github_look(alert),
        }
    }
}

pub struct StatusView {
    data: Status,
    /// What an app did because of the charger, on the same alert.
    more: String,
    since: Instant,
    card: Layer,
    /// The icon, and the ring that closes around it.
    sign: Layer,
    ring: ShapeVisual,
    circle: CompositionEllipseGeometry,
    pen: CompositionColorBrush,
    /// Charge inside the drawn battery.
    charge: ShapeVisual,
    cell: CompositionRoundedRectangleGeometry,
    fill: CompositionColorBrush,
    bubble: Layer,
    /// What a device has instead of all this, and those that wait their turn.
    device: Option<Card>,
    next: Vec<Status>,
    content: ContainerVisual,
    open: bool,
    /// How wide it is with the words of a special key.
    fit: f32,
    /// How high its long text is, and how far down it was scrolled.
    long: f32,
    read: f32,
}

impl StatusView {
    pub fn new(ui: &Ui, main: &Shape, data: Status) -> Result<Self> {
        let c = &ui.c;
        let (ring, circle, pen) = ring(ui, SIGN, 2.6)?;

        let charge = c.CreateShapeVisual()?;
        charge.SetSize(ui.v2(CELL))?;
        charge.SetOpacity(0.0)?;
        let cell = c.CreateRoundedRectangleGeometry()?;
        cell.SetCornerRadius(ui.v2((2.4, 2.4)))?;
        let fill = c.CreateColorBrush()?;
        let body = c.CreateSpriteShapeWithGeometry(&cell)?;
        body.SetFillBrush(&fill)?;
        charge.Shapes()?.Append(&body)?;

        let mut me = Self {
            data,
            more: String::new(),
            since: Instant::now(),
            card: ui.layer((GH_WIDE, TALL), |_| Ok(()))?,
            sign: ui.layer((SIGN, SIGN), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            ring, circle, pen, charge, cell, fill,
            device: None,
            next: vec![],
            content: main.content.clone(),
            open: false,
            fit: 0.0,
            long: 0.0,
            read: 0.0,
        };
        let put = main.content.Children()?;
        put.InsertAtTop(&me.card.visual)?;
        put.InsertAtTop(&me.ring)?;
        put.InsertAtTop(&me.sign.visual)?;
        put.InsertAtTop(&me.charge)?;
        me.seat(ui)?;
        me.measure(ui)?;
        me.draw(ui)?;
        Ok(me)
    }

    fn text(&self) -> Option<&str> {
        if let Status::App(a) = &self.data { Some(a.long.as_str()).filter(|t| !t.is_empty()) } else { None }
    }

    /// Makes room for a long text, or for none.
    fn measure(&mut self, ui: &Ui) -> Result<()> {
        if let Status::Switch(switch) = &self.data {
            // As wide for one state as for the other, so it stays still between them.
            let wide = |t: &str| ui.text.width(t, STATE);
            let state = match switch {
                Switch::Lock(..) => wide(tr("On"))?.max(wide(tr("Off"))?),
                Switch::Mic(_) => wide(tr("On"))?.max(wide(tr("Muted"))?),
                Switch::Sound(..) => wide(tr("Muted"))?.max(BAR.0),
                Switch::Light(_) => BAR.0,
                Switch::Language(_, layout) => wide(layout)?,
            };
            let gap = if state > 0.0 { 18.0 } else { 0.0 };
            self.fit = (AFTER + ui.text.width(&self.data.look().title, NAME)? + gap + state + PAD).ceil().min(GH_WIDE);
        }
        self.long = self.text().map_or(Ok(0.0), |t| ui.text.height(t, BODY, GH_WIDE - PAD * 2.0))?;
        self.read = self.read.min((self.long - READ).max(0.0));
        let tall = if self.long > 0.0 { self.size(Form::Expanded).1 } else { TALL };
        self.card.resize(ui, (GH_WIDE, tall))
    }

    /// Gives a device its card, and takes the old one away.
    fn seat(&mut self, ui: &Ui) -> Result<()> {
        if let Some(old) = self.device.take() {
            old.remove(&self.content)?;
        }
        if let Some(device) = self.data.device() {
            let example = matches!(self.data, Status::Example(_));
            self.device = Some(Card::new(ui, &self.content, device.clone(), example)?);
        }
        Ok(())
    }

    /// The next picture of a device.
    pub fn frame(&mut self, ui: &Ui, frame: super::device::Frame) -> Result<()> {
        self.device.as_mut().map_or(Ok(()), |d| d.frame(ui, frame))
    }

    /// How long it stays open, if not as long as most.
    pub fn stays(&self) -> Option<Duration> {
        // Long enough to read it. With the pointer on it, it stays anyway.
        let read = self.text().map(|t| Duration::from_millis(4000 + 55 * t.chars().count() as u64).min(Duration::from_secs(60)));
        let glimpse = self.is_switch().then_some(GLIMPSE);
        self.device.as_ref().map(Card::stays).or(read).or(glimpse)
    }

    /// A device that came while another one was shown.
    pub fn next(&mut self) -> Option<Status> {
        if self.next.is_empty() { None } else { Some(self.next.remove(0)) }
    }

    /// Lets go of what only a card that is open needs.
    pub fn rest(&mut self) -> Result<()> {
        match self.device.take_if(|_| !self.open) {
            Some(old) => old.remove(&self.content),
            None => Ok(()),
        }
    }

    pub fn is_github(&self) -> bool {
        matches!(self.data, Status::GitHub(_))
    }

    pub fn is_switch(&self) -> bool {
        matches!(self.data, Status::Switch(_))
    }

    /// Shows something new. True when it needs an alert of its own, false when
    /// it only adds to what is already open.
    pub fn replace(&mut self, ui: &Ui, data: Status) -> Result<bool> {
        let soon = self.since.elapsed() < TOGETHER;
        self.since = Instant::now();
        // The charger and what an app did about it are one alert, whichever came first.
        if soon && self.data.charger() {
            if let Some(more) = data.follows() {
                self.more = more.into();
                self.draw(ui)?;
                self.place(ui)?;
                return Ok(true);
            }
        }
        if let Some(more) = self.data.follows().filter(|_| soon && data.charger()) {
            self.more = more.into();
            self.data = data;
            self.draw(ui)?;
            if self.open {
                self.place(ui)?;
                self.charge_up(ui, 0)?;
            }
            return Ok(true);
        }
        self.more.clear();
        if let Status::Device(d) = &data {
            // Its levels came, for the card or for one that waits.
            if d.on && d.battery.any() {
                if let Some(Status::Device(waits)) = self.next.iter_mut().find(|n| n.device().is_some_and(|n| n.name == d.name && n.on)) {
                    waits.battery = d.battery;
                    return Ok(false);
                }
                let shown = matches!(&self.data, Status::Device(a) if a.name == d.name && a.on);
                if let Some(card) = self.device.as_mut().filter(|_| shown && self.open) {
                    card.levels(ui, d.battery)?;
                    self.data = data;
                    return Ok(true);
                }
                // The card is gone already.
                return Ok(false);
            }
            let other = matches!(&self.data, Status::Device(a) if a.name != d.name);
            if self.open && other {
                self.next.retain(|n| n.device().is_none_or(|n| n.name != d.name));
                self.next.push(data);
                return Ok(false);
            }
        }
        if let (Status::App(a), Status::App(b)) = (&self.data, &data) {
            // A key held down moves the bar, and does not start over.
            if self.open && (&a.from, &a.about) == (&b.from, &b.about) && self.data.look().slim == data.look().slim && a.long == b.long {
                self.data = data;
                self.draw(ui)?;
                return Ok(true);
            }
        }
        if self.open && self.is_switch() && matches!(data, Status::Switch(_)) {
            // Switched back at once, a key held down, or another of them.
            self.data = data;
            self.measure(ui)?;
            self.draw(ui)?;
            self.place(ui)?;
            return Ok(true);
        }
        self.data = data;
        self.read = 0.0;
        self.seat(ui)?;
        self.measure(ui)?;
        self.draw(ui)?;
        self.open = false;
        Ok(true)
    }

    fn draw(&self, ui: &Ui) -> Result<()> {
        if let Some(card) = &self.device {
            return card.write(ui);
        }
        let look = self.data.look();
        let (w, h) = self.size(Form::Expanded);
        let ink = if look.tint == GREY { 0.75 } else { 1.0 };
        self.card.redraw(ui, |c| {
            // The layer is as large as the largest card, so start at its left.
            let middle = h / 2.0;
            let right = w - PAD;
            let mut room = right;
            if let Some(level) = look.level {
                let (bw, bh) = (CELL.0 + 5.0, CELL.1 + 5.0);
                let x = right - bw - 2.5;
                c.frame((x, middle - bh / 2.0, bw, bh), 4.4, 1.3, &c.white(0.5)?);
                c.pill((x + bw + 1.4, middle - 2.2, 1.7, 4.4), &c.white(0.5)?);
                let area = (x - 60.0, middle - 11.0, 53.0, 22.0);
                let tint = if look.tint == BLUE { crate::theme::ink() } else { look.tint };
                c.text.draw(c.dc, &format!("{level}%"), style(14.5, 620.0, Align::Right), area, &c.color(tint, ink)?)?;
                room = x - 56.0;
            }
            if look.slim {
                // Seen through, the edge of the padlock would show on its body.
                tinted(c, look.icon, (PAD + 6.0, middle), 19.0, look.tint, if self.is_switch() { 1.0 } else { ink })?;
                let area = (AFTER, middle - 12.0, room - AFTER, 24.0);
                c.text.draw(c.dc, &look.title, NAME, area, &c.white(ink)?)?;
                let note = if self.more.is_empty() { &look.note } else { &self.more };
                if let Some(bar) = look.bar {
                    let (x, y) = (right - BAR.0, middle - BAR.1 / 2.0);
                    c.pill((x, y, BAR.0, BAR.1), &c.white(0.2)?);
                    c.pill((x, y, (BAR.0 * bar as f32 / 100.0).max(BAR.1), BAR.1), &c.white(1.0)?);
                    room = x - 10.0;
                }
                if self.is_switch() {
                    let x = area.0 + c.text.width(&look.title, NAME)? + 18.0;
                    return if x >= room { Ok(()) } else { c.text.draw(c.dc, note, STATE, (x, middle - 12.0, right - x, 24.0), &c.white(0.55)?) };
                }
                let x = area.0 + c.text.width(&look.title, NAME)? + 10.0;
                if note.is_empty() || x >= room {
                    return Ok(());
                }
                return c.text.draw(c.dc, note, style(14.0, 500.0, Align::Left), (x, middle - 12.0, room - x, 24.0), &c.white(0.55)?);
            }
            let x = PAD + SIGN + 14.0;
            if let Some(text) = self.text() {
                let middle = 16.0 + SIGN / 2.0;
                let mut room = right;
                if let Some(bar) = look.bar {
                    let (x, y) = (right - BAR.0, middle - BAR.1 / 2.0);
                    c.pill((x, y, BAR.0, BAR.1), &c.white(0.2)?);
                    c.pill((x, y, (BAR.0 * bar as f32 / 100.0).max(BAR.1), BAR.1), &c.white(1.0)?);
                    room = x - 10.0;
                }
                let up = if look.note.is_empty() { 11.5 } else { 21.0 };
                c.text.draw(c.dc, &look.title, style(16.0, 640.0, Align::Left), (x, middle - up, room - x, 23.0), &c.white(1.0)?)?;
                c.text.draw(c.dc, &look.note, style(13.5, 520.0, Align::Left), (x, middle + 1.0, room - x, 20.0), &c.white(0.55)?)?;
                let h = self.long.min(READ);
                c.text.page(c.dc, text, BODY, (PAD, TOP, w - PAD * 2.0, h), self.read, &c.white(0.9)?)?;
                return thumb(c, TOP, h, self.long, self.read, w);
            }
            let plain = look.tint == GREY || look.tint == crate::theme::ink();
            let under = c.color(if plain { crate::theme::ink() } else { look.tint }, if plain { 0.55 } else { 1.0 })?;
            let small = style(13.5, 520.0, Align::Left);
            // Only an app says more than fits on one line.
            let long = c.text.width(&look.note, small)? > room - x;
            let up = if long { 9.0 } else { 0.0 };
            c.text.draw(c.dc, &look.title, style(16.0, 640.0, Align::Left), (x, middle - 21.0 - up, room - x, 23.0), &c.white(1.0)?)?;
            if long {
                return c.text.wrap(c.dc, &look.note, small, (x, middle - 6.0, room - x, 38.0), &under);
            }
            c.text.draw(c.dc, &look.note, small, (x, middle + 1.0, room - x, 20.0), &under)
        })?;
        self.sign.redraw(ui, |c| {
            if look.slim {
                return Ok(());
            }
            c.disc((SIGN / 2.0, SIGN / 2.0), SIGN / 2.0 - 1.0, &c.color(look.tint, 0.18)?);
            tinted(c, look.icon, (SIGN / 2.0, SIGN / 2.0), 25.0, look.tint, ink)
        })
    }

    fn place(&self, ui: &Ui) -> Result<()> {
        let (w, h) = self.size(Form::Expanded);
        let x = left(w);
        self.card.visual.SetOffset(ui.v3((x, 0.0)))?;
        let sign = ui.v3((x + PAD, if self.long > 0.0 { 16.0 } else { (h - SIGN) / 2.0 }));
        self.sign.visual.SetOffset(sign)?;
        self.ring.SetOffset(sign)?;
        self.charge.SetOffset(ui.v3((x + w - PAD - CELL.0 - 5.0, (h - CELL.1) / 2.0)))
    }

    /// Fills the battery up to its level after `wait` milliseconds.
    fn charge_up(&self, ui: &Ui, wait: u64) -> Result<()> {
        let look = self.data.look();
        let Some(level) = look.level else {
            return ui.ease(&self.charge, "Opacity", 0.0, 100);
        };
        let tint = match level {
            0..=20 if look.tint != GREEN => RED,
            _ if look.tint == GREY => crate::theme::ink(),
            _ => GREEN,
        };
        self.fill.SetColor(color(tint, 1.0))?;
        let full = ui.v2((CELL.0 * (level as f32 / 100.0).max(0.12), CELL.1));
        self.charge.StopAnimation(&"Opacity".into())?;
        self.charge.SetOpacity(1.0)?;
        if !ui.motion {
            self.cell.StopAnimation(&"Size".into())?;
            return self.cell.SetSize(full);
        }
        let a = ui.c.CreateVector2KeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, Vector2 { x: 0.0, y: full.y })?;
        a.InsertKeyFrameWithEasingFunction(1.0, full, &soft(ui)?)?;
        a.SetDuration(ms(700))?;
        a.SetDelayTime(ms(wait))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        self.cell.StartAnimation(&"Size".into(), &a)?;
        if matches!(self.data, Status::Power(Change::Low(_))) {
            // Two slow blinks, enough to be noticed.
            let blink = ui.c.CreateScalarKeyFrameAnimation()?;
            for (at, to) in [(0.0, 1.0), (0.5, 0.25), (1.0, 1.0)] {
                blink.InsertKeyFrame(at, to)?;
            }
            blink.SetDuration(ms(620))?;
            blink.SetDelayTime(ms(wait + 500))?;
            blink.SetIterationCount(2)?;
            self.charge.StartAnimation(&"Opacity".into(), &blink)?;
        }
        Ok(())
    }

    /// Icon first, then the ring closes, then the battery fills.
    fn play(&self, ui: &Ui) -> Result<()> {
        let look = self.data.look();
        self.pen.SetColor(color(look.tint, 1.0))?;
        self.sign.show(ui, !look.slim)?;
        self.charge_up(ui, 240)?;
        self.ring.SetOpacity(if look.slim { 0.0 } else { 1.0 })?;
        let (from, to) = (0.0, 1.0);
        if !ui.motion {
            self.circle.StopAnimation(&HSTRING::from("TrimEnd"))?;
            return self.circle.SetTrimEnd(to);
        }
        let a = ui.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, from)?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &soft(ui)?)?;
        a.SetDuration(ms(620))?;
        a.SetDelayTime(ms(140))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        self.circle.StartAnimation(&"TrimEnd".into(), &a)?;
        pop(ui, &self.ring.cast()?, 0.82)
    }
}

/// Quick start and a long, soft end.
pub(super) fn soft(ui: &Ui) -> Result<CubicBezierEasingFunction> {
    ui.c.CreateCubicBezierEasingFunction(Vector2 { x: 0.22, y: 1.0 }, Vector2 { x: 0.36, y: 1.0 })
}

impl Activity for StatusView {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.measure(ui)?;
        self.draw(ui)
    }

    fn size(&self, _: Form) -> (f32, f32) {
        if matches!(self.data, Status::GitHub(_)) {
            return (GH_WIDE, TALL);
        }
        if self.long > 0.0 {
            return (GH_WIDE, TOP + self.long.min(READ) + 18.0);
        }
        if let Some(card) = &self.device {
            return (card.wide(), super::device::TALL);
        }
        if self.is_switch() {
            return (self.fit, SLIM.1);
        }
        match self.data.look().slim {
            true if self.more.is_empty() => SLIM,
            true => (SLIM_MORE, SLIM.1),
            false => (WIDE, TALL),
        }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let open = form == Form::Expanded;
        if self.data.device().is_some() {
            if let Some(card) = &mut self.device {
                match (open, self.open) {
                    (true, false) => card.play(ui)?,
                    (false, true) => card.close(ui)?,
                    _ => {}
                }
            }
            self.open = open;
            for hidden in [&self.ring.cast::<Visual>()?, &self.charge.cast()?] {
                hidden.SetOpacity(0.0)?;
            }
            self.sign.show(ui, false)?;
            return self.card.show(ui, false);
        }
        if open && !self.open {
            self.place(ui)?;
            self.play(ui)?;
        } else if !open {
            self.sign.show(ui, false)?;
            ui.ease(&self.ring, "Opacity", 0.0, 140)?;
            ui.ease(&self.charge, "Opacity", 0.0, 140)?;
        }
        self.open = open;
        self.card.show(ui, open)
    }

    /// Never detaches, but every activity has one.
    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, _: &Ui, _: Pointer, _: f32, _: f32) -> Result<bool> {
        Ok(false)
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let to = (self.read + by).clamp(0.0, (self.long - READ).max(0.0));
        if std::mem::replace(&mut self.read, to) == to {
            return Ok(false);
        }
        self.draw(ui)?;
        Ok(true)
    }

    /// Goes to the page of the system settings this is about, or opens the PR.
    fn open(&self) {
        if let Status::GitHub(alert) = &self.data {
            let _ = github::open_pr_url(&alert.url);
            return;
        }
        crate::launch::settings(match &self.data {
            Status::Power(_) => Place::Power,
            Status::Device(_) | Status::Example(_) => Place::Bluetooth,
            Status::App(a) => {
                if let Some(action) = &a.action {
                    plugins::click(&a.from, action, None);
                }
                return;
            }
            Status::GitHub(_) | Status::Switch(_) => return,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use github::CheckOutcome;

    fn sample(kind: AlertKind, repo: &str, number: u64, title: &str) -> PrAlert {
        PrAlert {
            dedupe_key: "k".into(),
            pr_id: "PR_1".into(),
            repo: repo.into(),
            number,
            title: title.into(),
            url: "https://github.com/org/repo/pull/42".into(),
            kind,
        }
    }

    #[test]
    fn github_alert_variants_have_distinct_titles_and_tints() {
        let passed = github_look(&sample(
            AlertKind::CheckPassed { name: "build".into(), outcome: CheckOutcome::Success },
            "org/repo", 42, "Fix bug",
        ));
        assert_eq!(passed.title, "build passed");
        assert_eq!(passed.note, "org/repo #42 \u{b7} Fix bug");
        assert_eq!(passed.tint, GREEN);
        assert!(!passed.slim);

        let failed = github_look(&sample(
            AlertKind::CheckFailed { name: "lint".into(), outcome: CheckOutcome::Failure },
            "org/repo", 42, "Fix bug",
        ));
        assert_eq!(failed.title, "lint failed");
        assert_eq!(failed.tint, RED);

        let req = github_look(&sample(AlertKind::ReviewRequested, "org/repo", 42, "Fix bug"));
        assert_eq!(req.title, "Review requested");
        assert_eq!(req.tint, BLUE);

        let approved = github_look(&sample(
            AlertKind::ReviewSubmitted { reviewer: Some("alice".into()), state: ReviewState::Approved },
            "org/repo", 42, "Fix bug",
        ));
        assert_eq!(approved.title, "alice approved");
        assert_eq!(approved.tint, GREEN);

        let changes = github_look(&sample(
            AlertKind::ReviewSubmitted { reviewer: None, state: ReviewState::ChangesRequested },
            "org/repo", 42, "Fix bug",
        ));
        assert_eq!(changes.title, "Changes requested");
        assert_eq!(changes.tint, RED);

        let merged = github_look(&sample(AlertKind::Merged, "org/repo", 42, "Fix bug"));
        assert_eq!(merged.title, "Pull request merged");
        assert_eq!(merged.tint, PURPLE);
    }

    #[test]
    fn github_alert_handles_missing_metadata_gracefully() {
        let empty = github_look(&sample(
            AlertKind::CheckFailed { name: "  ".into(), outcome: CheckOutcome::Failure },
            "", 0, "  ",
        ));
        assert_eq!(empty.title, "Check failed");
        assert_eq!(empty.note, "Pull request");

        let only_num = github_look(&sample(AlertKind::Merged, "", 7, ""));
        assert_eq!(only_num.note, "PR #7");

        let only_repo = github_look(&sample(AlertKind::Merged, "org/repo", 0, ""));
        assert_eq!(only_repo.note, "org/repo");

        let only_title = github_look(&sample(AlertKind::Merged, "", 0, "Ship it"));
        assert_eq!(only_title.note, "Ship it");
    }

    #[test]
    fn github_alert_sanitizes_newlines_control_chars_and_bidi() {
        let look = github_look(&sample(
            AlertKind::CheckFailed {
                name: "ci\n\u{0007}\u{202e}job".into(),
                outcome: CheckOutcome::Failure,
            },
            "org/\nrepo\u{202e}",
            42,
            "fix\r\nbug\u{001b}[31m\u{2066}title",
        ));
        assert!(!look.title.contains('\n') && !look.title.contains('\u{0007}') && !look.title.contains('\u{202e}'));
        assert!(look.title.contains('\u{25a1}'));
        assert!(!look.note.contains('\n') && !look.note.contains('\r') && !look.note.contains('\u{001b}') && !look.note.contains('\u{202e}') && !look.note.contains('\u{2066}'));
    }
}
