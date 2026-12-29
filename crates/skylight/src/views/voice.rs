//! A voice channel: who is in it, who is talking, mute and deafen.

use super::parts::{tinted, Slider};
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::{fill, tr};
use crate::launch;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::ai::now;
use crate::sources::apps::stem;
use crate::sources::mixer::{sounds, Sound};
use crate::sources::voice::{self, Person, Remote, Room};
use crate::ui::{Canvas, Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::UI::Composition::ContainerVisual;

type Rgb = (f32, f32, f32);
const GREEN: Rgb = (0.19, 0.82, 0.35);
const RED: Rgb = (1.0, 0.27, 0.23);
const PAD: f32 = 22.0;
const COMPACT: f32 = 204.0;
/// A face stays this long after its last word, so pauses do not flicker.
const LINGER: Duration = Duration::from_millis(550);
/// Faces beside the picture, and the room each one takes.
const SEATS: usize = 3;
const SEAT: f32 = 29.0;
const MORE: f32 = 24.0;
/// The open card.
const TOP: f32 = 18.0;
const ICON: f32 = 42.0;
const LIST_Y: f32 = 74.0;
const ROW: f32 = 38.0;
const MAX_ROWS: usize = 5;
const FOOT: f32 = 66.0;
const BUTTON: (f32, f32) = (106.0, 38.0);
const DEAFEN_X: f32 = PAD + BUTTON.0 + 8.0;
const LOUD: (f32, f32) = (136.0, 6.0);

/// Who was heard last, in the order they began.
#[derive(Default)]
struct Floor(Vec<(String, Option<Instant>)>);

impl Floor {
    fn follow(&mut self, people: &[Person], now: Instant) {
        self.0.retain(|s| people.iter().any(|p| p.id == s.0));
        for p in people {
            match self.0.iter_mut().find(|s| s.0 == p.id) {
                Some(seat) if p.talking => seat.1 = None,
                Some(seat) => { seat.1.get_or_insert(now); }
                None if p.talking => self.0.push((p.id.clone(), None)),
                None => {}
            }
        }
    }

    fn settle(&mut self, now: Instant) {
        self.0.retain(|s| s.1.is_none_or(|t| now.duration_since(t) < LINGER));
    }

    /// Time until the next face leaves.
    fn next(&self, now: Instant) -> Option<Duration> {
        self.0.iter().filter_map(|s| s.1).map(|t| LINGER.saturating_sub(now.duration_since(t))).min()
    }

    /// Width of the pill beside the bar.
    fn width(&self) -> f32 {
        match self.0.len() {
            0 => PILL,
            n if n <= SEATS => PILL + SEAT * n as f32 + 3.0,
            _ => PILL + SEAT * SEATS as f32 + MORE,
        }
    }
}

pub struct Voice {
    /// Width of the open card.
    wide_card: f32,
    room: Room,
    remote: Option<Remote>,
    floor: Floor,
    /// Faces beside the picture. Kept a moment after they fade out.
    faces: Vec<(String, Layer)>,
    gone: Vec<Layer>,
    more: Layer,
    /// Holds the picture and the faces, at the left end of the pill.
    side: ContainerVisual,
    picture: Layer,
    pill: Layer,
    card: Layer,
    loud: Slider,
    /// Mute and deafen.
    keys: [Bead; 2],
    from: f32,
    sound: Option<Sound>,
    grab: bool,
    form: Form,
}

impl Voice {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape, room: Room, remote: Option<Remote>) -> Result<Self> {
        let tall = LIST_Y + ROW * MAX_ROWS as f32 + FOOT;
        let card = ui.layer((W, tall), |_| Ok(()))?;
        let on: ContainerVisual = card.visual.cast()?;
        let mut me = Self {
            wide_card: W,
            room, remote,
            floor: Floor::default(),
            faces: vec![],
            gone: vec![],
            more: ui.layer((MORE, PILL), |_| Ok(()))?,
            side: bubble.left_box(ui)?,
            picture: ui.layer((PILL, PILL), |_| Ok(()))?,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            card,
            loud: Slider::new(ui, LOUD)?,
            keys: [Bead::button(ui, &on, false)?, Bead::button(ui, &on, false)?],
            from: left(W),
            sound: None,
            grab: false,
            form: Form::Hidden,
        };
        let put = main.content.Children()?;
        for (layer, w) in [(&me.card, W), (&me.pill, COMPACT)] {
            layer.visual.SetOffset(ui.v3((left(w), 0.0)))?;
            put.InsertAtTop(&layer.visual)?;
        }
        me.loud.root.SetOpacity(0.0)?;
        put.InsertAtTop(&me.loud.root)?;
        me.more.visual.SetOffset(ui.v3((PILL + SEAT * SEATS as f32 - 3.0, 0.0)))?;
        me.side.Children()?.InsertAtTop(&me.more.visual)?;
        me.side.Children()?.InsertAtTop(&me.picture.visual)?;
        me.draw(ui)?;
        Ok(me)
    }

    pub fn remove(&self, main: &Shape, bubble: &Shape) -> Result<()> {
        let put = main.content.Children()?;
        put.Remove(&self.card.visual)?;
        put.Remove(&self.pill.visual)?;
        put.Remove(&self.loud.root)?;
        bubble.content.Children()?.Remove(&self.side)
    }

    /// True when the pill or the card changed its size.
    pub fn update(&mut self, ui: &Ui, room: Room) -> Result<bool> {
        let before = (self.ball(), self.size(Form::Expanded));
        self.room = room;
        self.floor.follow(&self.room.people, Instant::now());
        self.seat(ui)?;
        self.draw(ui)?;
        Ok(before != (self.ball(), self.size(Form::Expanded)))
    }

    pub fn settle(&mut self, ui: &Ui) -> Result<bool> {
        let before = self.ball();
        self.floor.settle(Instant::now());
        self.seat(ui)?;
        Ok(before != self.ball())
    }

    pub fn next(&self) -> Option<Duration> {
        self.floor.next(Instant::now()).map(|d| d + Duration::from_millis(10))
    }

    /// Once a second, for the clock.
    pub fn tick(&mut self, ui: &Ui) -> Result<()> {
        if matches!(self.form, Form::Compact | Form::Expanded) { self.draw(ui) } else { Ok(()) }
    }

    /// Gives everyone who talks a face beside the picture.
    fn seat(&mut self, ui: &Ui) -> Result<()> {
        let put = self.side.Children()?;
        let shown: Vec<String> = self.floor.0.iter().take(SEATS).map(|s| s.0.clone()).collect();
        // Those that faded out earlier are invisible by now.
        for old in self.gone.drain(..) {
            put.Remove(&old.visual)?;
        }
        for i in (0..self.faces.len()).rev() {
            if !shown.contains(&self.faces[i].0) {
                let (_, layer) = self.faces.remove(i);
                layer.swap(ui, false)?;
                self.gone.push(layer);
            }
        }
        for (i, id) in shown.iter().enumerate() {
            let Some(person) = self.room.people.iter().find(|p| p.id == *id) else { continue };
            let at = ui.v3((PILL - 2.0 + SEAT * i as f32, (PILL - 30.0) / 2.0));
            let known = self.faces.iter().position(|f| f.0 == *id);
            let layer = match known {
                Some(at) => &self.faces[at].1,
                None => {
                    let layer = ui.layer((30.0, 30.0), |_| Ok(()))?;
                    layer.visual.SetOffset(at)?;
                    put.InsertAtTop(&layer.visual)?;
                    self.faces.push((id.clone(), layer));
                    &self.faces[self.faces.len() - 1].1
                }
            };
            layer.redraw(ui, |c| {
                face(ui, c, person, (15.0, 15.0), 11.0)?;
                c.arc((15.0, 15.0), 13.2, 1.8, 1.0, &c.color(GREEN, 1.0)?)
            })?;
            ui.spring_v3(&layer.visual, "Offset", at)?;
            if known.is_none() {
                layer.swap(ui, true)?;
            }
        }
        let extra = self.floor.0.len().saturating_sub(SEATS);
        if extra > 0 {
            self.more.redraw(ui, |c| {
                let text = format!("+{extra}");
                c.text.draw(c.dc, &text, style(12.0, 650.0, Align::Center), (0.0, 0.0, MORE, PILL), &c.white(0.8)?)
            })?;
        }
        self.more.swap(ui, extra > 0)
    }

    fn rows(&self) -> usize {
        self.room.people.len().div_ceil(2).clamp(1, MAX_ROWS)
    }

    fn loud_x(&self) -> f32 {
        self.wide_card - PAD - LOUD.0
    }

    fn foot(&self) -> f32 {
        LIST_Y + ROW * self.rows() as f32 + 10.0
    }

    /// The server's picture, or the people of a private call.
    fn sign(&self, ui: &Ui, c: &Canvas, (x, y): (f32, f32), radius: f32) -> Result<()> {
        if let Some(icon) = &self.room.icon {
            return ui.gpu.circle(c.dc, &icon.pixels, icon.side, (x, y), radius);
        }
        // Others first: the user knows what they look like themselves.
        let mut all: Vec<&Person> = self.room.people.iter().collect();
        all.sort_by_key(|p| p.id == self.room.me);
        let (small, places): (f32, &[(f32, f32)]) = match all.len() {
            0 | 1 => (1.0, &[(0.0, 0.0)]),
            2 => (0.68, &[(0.32, 0.32), (-0.32, -0.32)]),
            _ => (0.56, &[(0.44, 0.36), (-0.44, 0.36), (0.0, -0.44)]),
        };
        for (person, (dx, dy)) in all.iter().zip(places).collect::<Vec<_>>().into_iter().rev() {
            let at = (x + dx * radius, y + dy * radius);
            c.disc(at, radius * small + 1.2, &c.color((0.0, 0.0, 0.0), 1.0)?);
            face(ui, c, person, at, radius * small)?;
        }
        Ok(())
    }

    /// Red mark for muted or deafened, at the lower right of a picture.
    fn mark(&self, c: &Canvas, (x, y): (f32, f32), size: f32) -> Result<()> {
        let glyph = match (self.room.deaf, self.room.muted) {
            (true, _) => &icons::HEADPHONES_OFF,
            (_, true) => &icons::MIC_OFF,
            _ => return Ok(()),
        };
        c.disc((x, y), size / 2.0 + 1.5, &c.color((0.0, 0.0, 0.0), 1.0)?);
        c.disc((x, y), size / 2.0, &c.color(RED, 1.0)?);
        tinted(c, glyph, (x, y), size * 0.74, (1.0, 1.0, 1.0), 1.0)
    }

    fn draw_keys(&mut self, ui: &Ui) -> Result<()> {
        let (y, deaf) = (self.foot(), self.room.deaf);
        let all = [
            (PAD, self.room.muted || deaf, [&icons::MIC, &icons::MIC_OFF], tr("Mute")),
            (DEAFEN_X, deaf, [&icons::HEADPHONES, &icons::HEADPHONES_OFF], tr("Deafen")),
        ];
        for (key, (x, on, glyphs, word)) in self.keys.iter_mut().zip(all) {
            key.write(ui, self.from, (x, y, BUTTON.0, BUTTON.1), |c| {
                if on {
                    c.pill((0.0, 0.0, BUTTON.0, BUTTON.1), &c.white(0.95)?);
                }
                let ink = if on { RED } else { crate::theme::ink() };
                tinted(c, glyphs[on as usize], (22.0, BUTTON.1 / 2.0), 19.0, ink, 1.0)?;
                let area = (37.0, 0.0, BUTTON.0 - 40.0, BUTTON.1);
                c.text.draw(c.dc, word, style(14.0, 620.0, Align::Left), area, &c.color(ink, 1.0)?)
            })?;
        }
        Ok(())
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        if self.form == Form::Expanded {
            self.draw_keys(ui)?;
        }
        let long = (now() - self.room.since).max(0);
        let time = match long / 3600 {
            0 => format!("{}:{:02}", long / 60, long % 60),
            h => format!("{h}:{:02}:{:02}", long / 60 % 60, long % 60),
        };
        let small = |c: &Canvas| {
            self.sign(ui, c, (PILL / 2.0, PILL / 2.0), 13.0)?;
            self.mark(c, (PILL - 9.0, PILL - 9.5), 13.0)
        };
        match self.form {
            Form::Hidden | Form::Bar(_) | Form::Wings(..) | Form::Step => self.picture.redraw(ui, small),
            Form::Compact => self.pill.redraw(ui, |c| {
                small(c)?;
                let area = (COMPACT - 84.0, 0.0, 70.0, PILL);
                c.text.draw(c.dc, &time, style(14.0, 600.0, Align::Right), area, &c.color(GREEN, 1.0)?)
            }),
            Form::Expanded => self.card.redraw(ui, |c| self.draw_card(ui, c, &time)),
        }
    }

    fn draw_card(&self, ui: &Ui, c: &Canvas, time: &str) -> Result<()> {
        let room = &self.room;
        let width = self.wide_card;
        let column = (width - PAD * 2.0) / 2.0;
        self.sign(ui, c, (PAD + ICON / 2.0, TOP + ICON / 2.0), ICON / 2.0)?;
        let (x, w) = (PAD + ICON + 14.0, width - PAD * 2.0 - ICON - 14.0 - 90.0);
        let (title, below) = match (room.name.is_empty(), room.server.is_empty()) {
            (true, _) => (tr("Call").to_string(), people(room.people.len())),
            (_, true) => (room.name.clone(), people(room.people.len())),
            _ => (room.name.clone(), room.server.clone()),
        };
        let below = if room.refused { fill(tr("{} did not accept that"), &[("", &voice::name())]) } else { below };
        c.text.draw(c.dc, &title, style(16.0, 620.0, Align::Left), (x, TOP, w, 24.0), &c.white(1.0)?)?;
        c.text.draw(c.dc, &below, style(14.0, 500.0, Align::Left), (x, TOP + 22.0, w, 20.0), &c.white(0.55)?)?;
        let area = (width - PAD - 90.0, TOP, 90.0, ICON);
        c.text.draw(c.dc, time, style(20.0, 600.0, Align::Right), area, &c.white(1.0)?)?;

        let fits = MAX_ROWS * 2;
        let over = room.people.len() > fits;
        for (i, p) in room.people.iter().take(if over { fits - 1 } else { fits }).enumerate() {
            let (x, y) = (PAD + (i % 2) as f32 * column, LIST_Y + (i / 2) as f32 * ROW + ROW / 2.0);
            face(ui, c, p, (x + 14.0, y), 13.0)?;
            if p.talking {
                c.arc((x + 14.0, y), 15.3, 1.9, 1.0, &c.color(GREEN, 1.0)?)?;
            }
            // The user's own row always agrees with the buttons.
            let (deaf, muted) = if p.id == room.me { (room.deaf, room.muted) } else { (p.deaf, p.muted) };
            let (glyph, off) = match (deaf, muted) {
                (true, _) => (&icons::HEADPHONES_OFF, true),
                (_, off) => (&icons::MIC_OFF, off),
            };
            if off {
                tinted(c, glyph, (x + column - 24.0, y), 17.0, RED, 0.95)?;
            }
            let you = if p.id == room.me { tr("You") } else { &p.name };
            let wide = column - 38.0 - if off { 36.0 } else { 14.0 };
            let ink = c.white(if p.talking { 1.0 } else { 0.78 })?;
            c.text.draw(c.dc, you, style(14.0, 560.0, Align::Left), (x + 38.0, y - 11.0, wide, 22.0), &ink)?;
        }
        if over {
            let (x, y) = (PAD + column, LIST_Y + (MAX_ROWS - 1) as f32 * ROW);
            let text = fill(tr("{} more"), &[("", &(room.people.len() - fits + 1))]);
            c.text.draw(c.dc, &text, style(14.0, 560.0, Align::Left), (x + 4.0, y, column, ROW), &c.white(0.55)?)?;
        }

        let y = self.foot();
        if self.sound.is_some() {
            tinted(c, &icons::SPEAKER, (self.loud_x() - 17.0, y + BUTTON.1 / 2.0), 19.0, crate::theme::ink(), 0.6)?;
        }
        Ok(())
    }
}

fn people(n: usize) -> String {
    if n == 1 { tr("Only you").into() } else { fill(tr("{n} people"), &[("n", &n)]) }
}

/// Round picture, or the first letter on a colour of their own.
fn face(ui: &Ui, c: &Canvas, p: &Person, at: (f32, f32), radius: f32) -> Result<()> {
    if let Some(art) = &p.picture {
        return ui.gpu.circle(c.dc, &art.pixels, art.side, at, radius);
    }
    const TINTS: [Rgb; 5] =
        [(0.35, 0.34, 0.84), (0.0, 0.48, 0.8), (0.8, 0.36, 0.1), (0.69, 0.32, 0.77), (0.16, 0.55, 0.38)];
    let tint = TINTS[p.id.bytes().map(usize::from).sum::<usize>() % TINTS.len()];
    c.disc(at, radius, &c.color(tint, 1.0)?);
    let letter: String = p.name.chars().find(|l| l.is_alphanumeric()).into_iter().flat_map(char::to_uppercase).collect();
    let area = (at.0 - radius, at.1 - radius, radius * 2.0, radius * 2.0);
    c.text.draw(c.dc, &letter, style(radius * 1.05, 650.0, Align::Center), area, &c.color((1.0, 1.0, 1.0), 1.0)?)
}

impl Activity for Voice {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.seat(ui)?;
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, self.foot() + BUTTON.1 + 18.0) } else { (COMPACT, PILL) }
    }

    fn ball(&self) -> f32 {
        self.floor.width()
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let open = form == Form::Expanded;
        if open && self.form != form {
            let mine = stem(&self.room.path);
            self.sound = sounds().into_iter().find(|s| s.stem == mine);
            if let Some(s) = &self.sound {
                self.loud.set(ui, s.volume)?;
            }
        }
        self.form = form;
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, open)?;
        let at = (left(self.wide_card) + self.loud_x(), self.foot() + (BUTTON.1 - LOUD.1) / 2.0);
        ui.spring_v3(&self.loud.root, "Offset", ui.v3(at))?;
        let loud = open && self.sound.is_some();
        ui.ease(&self.loud.root, "Opacity", if loud { 1.0 } else { 0.0 }, if loud { 320 } else { 120 })
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide_card == col.width {
            return Ok(());
        }
        self.wide_card = col.width;
        self.from = col.from;
        self.card.resize(ui, (col.width, LIST_Y + ROW * MAX_ROWS as f32 + FOOT))?;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        self.keys.iter().find(|k| k.held())
    }

    fn bubble(&self) -> &Layer {
        &self.picture
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        let top = self.foot();
        if what == Pointer::Down {
            let row = (top..=top + BUTTON.1).contains(&y);
            self.grab = self.sound.is_some() && x >= self.loud_x() - 10.0 && row;
            if self.grab {
                self.loud.hold(ui, true)?;
            }
            for (from, deafen) in [(PAD, false), (DEAFEN_X, true)] {
                if row && (from..=from + BUTTON.0).contains(&x) {
                    self.keys[deafen as usize].press_on(ui, (from, top, BUTTON.0, BUTTON.1))?;
                    if let Some(remote) = &self.remote {
                        if deafen { remote.deafen() } else { remote.mute() }
                    }
                    return Ok(true);
                }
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
        // Only the channel itself leads to the app, not a missed button.
        Ok(y > LIST_Y)
    }

    fn open(&self) {
        launch::focus_process(&self.room.pids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people(talking: &[&str]) -> Vec<Person> {
        ["a", "b", "c", "d"]
            .map(|id| Person { id: id.into(), talking: talking.contains(&id), ..Default::default() })
            .into()
    }

    #[test]
    fn faces_come_at_once_and_leave_a_moment_later() {
        let (mut f, t) = (Floor::default(), Instant::now());
        f.follow(&people(&["b"]), t);
        assert_eq!((f.0.len(), f.next(t)), (1, None));
        f.follow(&people(&[]), t);
        f.settle(t + LINGER / 2);
        assert_eq!(f.0.len(), 1);
        // A short pause between words keeps the face.
        f.follow(&people(&["b"]), t + LINGER / 2);
        f.settle(t + LINGER * 2);
        assert_eq!(f.0.len(), 1);
        f.follow(&people(&["a"]), t + LINGER * 2);
        assert_eq!(f.0.iter().map(|s| &*s.0).collect::<Vec<_>>(), ["b", "a"]);
        f.settle(t + LINGER * 3);
        assert_eq!(f.0.iter().map(|s| &*s.0).collect::<Vec<_>>(), ["a"]);
        // Someone who left the call goes at once.
        f.follow(&[], t + LINGER * 3);
        assert!(f.0.is_empty());
    }

    #[test]
    fn the_pill_grows_for_three_faces_at_most() {
        let (mut f, t) = (Floor::default(), Instant::now());
        assert_eq!(f.width(), PILL);
        f.follow(&people(&["a", "b", "c"]), t);
        let three = f.width();
        f.follow(&people(&["a", "b", "c", "d"]), t);
        assert!(f.width() > three && f.width() < three + SEAT);
    }
}
