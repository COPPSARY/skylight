//! The cards of plugins, one at a time. Scrolling leads to the others.

use super::ai::{thumb, BODY};
use super::parts::{self, tinted};
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::tr;
use crate::render::icons::{self, Icon};
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::plugins::{self, Action, Card, ACTIONS};
use crate::theme::{busy, from_hsv, on_paper, to_hsv};
use crate::ui::{Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};

const PAD: f32 = 22.0;
const COMPACT: f32 = 220.0;
/// Where the text starts, beside the icon.
const TEXT: f32 = PAD + 56.0;
const FOOT: f32 = 18.0;
const BUTTON: f32 = 30.0;
const GAP: f32 = 8.0;
/// As much of a long text is seen at once. The rest scrolls.
const READ: f32 = 190.0;
/// Scrolling this far leads to the next card, and this soon to no further one.
const TURN: f32 = 40.0;
const REST: Duration = Duration::from_millis(350);
/// How far the pointer may go while it is pressed, for a click.
const STILL: f32 = 6.0;
type Rgb = (f32, f32, f32);
/// A box: x, y, width and height.
type Area = (f32, f32, f32, f32);
const SKY: Rgb = (0.45, 0.78, 1.0);

/// Where everything on the open card is.
#[derive(Debug, PartialEq)]
struct Plan {
    name: Area,
    title: Area,
    text: Option<Area>,
    lines: Vec<Area>,
    long: Option<Area>,
    buttons: Vec<Area>,
    progress: Option<Area>,
    badge: Option<Area>,
    tall: f32,
}

/// `long` is how high its long text is.
fn plan(card: &Card, width: f32, long: f32) -> Plan {
    let wide = width - TEXT - PAD;
    let mut y = 15.0;
    let mut row = |tall: f32| {
        y += tall;
        (TEXT, y - tall, wide, tall)
    };
    let name = row(17.0);
    let badge = (!card.badge.is_empty()).then(|| (TEXT + wide - 90.0, name.1, 90.0, 17.0));
    let title = row(24.0);
    let text = (!card.text.is_empty()).then(|| row(21.0));
    let lines = card.lines.iter().map(|_| row(19.0)).collect();
    let long = (!card.long.is_empty()).then(|| {
        row(5.0);
        row(long.min(READ))
    });
    let progress = (card.progress >= 0.0).then(|| {
        y += 6.0;
        let a = (TEXT, y, wide, 8.0);
        y += 14.0;
        a
    });
    let mut buttons = vec![];
    if !card.actions.is_empty() {
        y += 9.0;
        let most = (wide - GAP * (ACTIONS - 1) as f32) / ACTIONS as f32;
        let mut x = TEXT;
        for action in &card.actions {
            let w = (crate::settings::units(&action.label) * 7.6 + 26.0).clamp(56.0, most);
            buttons.push((x, y, w, BUTTON));
            x += w + GAP;
        }
        y += BUTTON;
    }
    Plan { name, title, text, lines, long, buttons, progress, badge, tall: y + FOOT }
}

fn inside(a: Area, x: f32, y: f32) -> bool {
    (a.0..a.0 + a.2).contains(&x) && (a.1..a.1 + a.3).contains(&y)
}

/// The icons a plugin can ask for by name.
pub(super) fn glyph(name: &str) -> &'static Icon {
    match name {
        "alert" => &icons::ALERT,
        "balance" => &icons::BALANCE,
        "battery" => &icons::BATTERY,
        "bell" => &icons::BELL,
        "bolt" => &icons::BOLT,
        "check" => &icons::CHECK,
        "cross" => &icons::CROSS,
        "download" => &icons::DOWNLOAD,
        "drop" => &icons::DROP,
        "gauge" => &icons::GAUGE,
        "keyboard" => &icons::KEYBOARD,
        "leaf" => &icons::LEAF,
        "mic" => &icons::MIC,
        "mic-off" => &icons::MIC_OFF,
        "moon" => &icons::MOON,
        "note" => &icons::NOTE,
        "phone" => &icons::PHONE,
        "photo" => &icons::PHOTO,
        "plug" => &icons::PLUG,
        "repeat" => &icons::REPEAT,
        "screen" => &icons::SCREEN,
        "star" => &icons::STAR,
        "sun" => &icons::SUN,
        "timer" => &icons::TIMER,
        _ => &icons::PROMPT,
    }
}

/// Its colour, light enough to be seen on a dark island.
fn tint(card: &Card) -> Rgb {
    card.tint.map_or(SKY, light)
}

pub(super) fn light(given: [u8; 3]) -> Rgb {
    let (h, s, v) = to_hsv(given);
    let [r, g, b] = from_hsv(h, s, v.max(0.6)).map(|v| v as f32 / 255.0);
    (r, g, b)
}

/// All cards by plugin, and the one on show. No drawing here.
#[derive(Default)]
struct Deck {
    cards: Vec<(String, Card)>,
    now: String,
    /// The button that is held down: its plugin and id.
    held: Option<(String, String)>,
    /// Where the card was pressed beside its buttons, and which one.
    spot: Option<(String, f32, f32)>,
    /// How high the long text of the one on show is, and how far down it was scrolled.
    long: f32,
    read: f32,
}

impl Deck {
    fn at(&self) -> Option<usize> {
        self.cards.iter().position(|c| c.0 == self.now)
    }

    fn card(&self) -> Option<&Card> {
        self.at().map(|at| &self.cards[at].1)
    }

    /// True when that changed anything.
    fn put(&mut self, id: &str, card: Option<Card>) -> bool {
        let old = self.cards.iter().position(|c| c.0 == id);
        match (old, card) {
            (Some(at), Some(card)) if self.cards[at].1 == card => return false,
            (Some(at), Some(card)) => {
                if id == self.now && self.cards[at].1.long != card.long {
                    self.read = 0.0;
                }
                self.cards[at].1 = card;
            }
            (Some(at), None) => drop(self.cards.remove(at)),
            (None, Some(card)) => {
                self.cards.push((id.into(), card));
                self.cards.sort_by(|a, b| a.0.cmp(&b.0));
            }
            (None, None) => return false,
        }
        if self.at().is_none() {
            self.now = self.cards.first().map(|c| c.0.clone()).unwrap_or_default();
            self.read = 0.0;
        }
        true
    }

    /// The closed island shows one that asked to be there.
    fn close(&mut self) {
        self.held = None;
        if !self.card().is_some_and(|c| c.live) {
            if let Some(card) = self.cards.iter().find(|c| c.1.live) {
                self.now = card.0.clone();
                self.read = 0.0;
            }
        }
    }

    fn turn(&mut self, by: isize) -> bool {
        let next = self.at().and_then(|at| at.checked_add_signed(by)).and_then(|at| self.cards.get(at));
        let Some(next) = next else { return false };
        self.now = next.0.clone();
        self.held = None;
        self.read = 0.0;
        true
    }

    /// Moves the long text. False when it is at its end, or all of it is seen.
    fn read(&mut self, by: f32) -> bool {
        let to = (self.read + by).clamp(0.0, (self.long - READ).max(0.0));
        std::mem::replace(&mut self.read, to) != to
    }

    fn button(&self, width: f32, x: f32, y: f32) -> Option<&Action> {
        let card = self.card()?;
        let at = plan(card, width, self.long).buttons.iter().position(|b| inside(*b, x, y))?;
        card.actions.get(at)
    }

    /// True when a button is pressed.
    fn press(&mut self, width: f32, x: f32, y: f32) -> bool {
        self.held = self.button(width, x, y).map(|a| (self.now.clone(), a.id.clone()));
        self.spot = self.held.is_none().then(|| (self.now.clone(), x, y));
        self.held.is_some()
    }

    /// The link of the card, if that was clicked and not a button or a swipe.
    fn link(&mut self, x: f32, y: f32) -> Option<String> {
        let (id, from_x, from_y) = self.spot.take()?;
        let still = (x - from_x).hypot(y - from_y) < STILL;
        self.card().filter(|c| still && id == self.now && !c.url.is_empty()).map(|c| c.url.clone())
    }

    /// The button that was clicked: pressed, and let go on it. Not one that a
    /// swipe ended on, nor one that took its place meanwhile.
    fn release(&mut self, width: f32, x: f32, y: f32) -> Option<(String, String)> {
        let held = self.held.take()?;
        let on = self.button(width, x, y)?;
        (held.0 == self.now && held.1 == on.id).then_some(held)
    }
}

pub struct Plugins {
    deck: Deck,
    form: Form,
    wide_card: f32,
    /// Where the open card starts on the canvas.
    from: f32,
    /// Size the card was last drawn at.
    size: (f32, f32),
    scrolled: f32,
    turned: Option<Instant>,
    card: Layer,
    pill: Layer,
    bubble: Layer,
    /// The buttons of the card.
    keys: Vec<Bead>,
}

impl Plugins {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let size = (W, PILL);
        let mut me = Self {
            deck: Deck::default(),
            form: Form::Hidden,
            wide_card: W,
            from: left(W),
            size,
            scrolled: 0.0,
            turned: None,
            card: ui.layer(size, |_| Ok(()))?,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            keys: vec![],
        };
        for _ in 0..ACTIONS {
            me.keys.push(Bead::button(ui, &me.card.visual.cast()?, false)?);
        }
        for (layer, w) in [(&me.card, W), (&me.pill, COMPACT)] {
            layer.visual.SetOffset(ui.v3((left(w), 0.0)))?;
            main.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    /// A new card, or none any more. True when it changed.
    pub fn put(&mut self, ui: &Ui, id: &str, card: Option<Card>) -> Result<bool> {
        let changed = self.deck.put(id, card);
        if changed {
            self.settle(ui)?;
        }
        Ok(changed)
    }

    /// Takes the cards of all others away. True when there were any.
    pub fn keep(&mut self, ui: &Ui, stays: impl Fn(&str) -> bool) -> Result<bool> {
        let gone: Vec<String> = self.deck.cards.iter().filter(|c| !stays(&c.0)).map(|c| c.0.clone()).collect();
        for id in &gone {
            self.deck.put(id, None);
        }
        if !gone.is_empty() {
            self.settle(ui)?;
        }
        Ok(!gone.is_empty())
    }

    /// What they show, by plugin.
    pub fn cards(&self) -> impl Iterator<Item = &(String, Card)> {
        self.deck.cards.iter()
    }

    /// Whether there is a card, and one for the closed island.
    pub fn state(&self) -> (bool, bool) {
        (!self.deck.cards.is_empty(), self.deck.cards.iter().any(|c| c.1.live))
    }

    fn settle(&mut self, ui: &Ui) -> Result<()> {
        if self.form != Form::Expanded {
            self.deck.close();
        }
        self.draw(ui)
    }

    fn tall(&self) -> f32 {
        self.deck.card().map_or(PILL, |c| plan(c, self.wide_card, self.deck.long).tall)
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        self.deck.long = match self.deck.card() {
            Some(c) if !c.long.is_empty() => ui.text.height(&c.long, BODY, self.wide_card - TEXT - PAD)?,
            _ => 0.0,
        };
        // It may have become shorter.
        self.deck.read(0.0);
        let size = (self.wide_card, self.tall());
        let Some(card) = self.deck.card() else { return Ok(()) };
        let (glyph, tint) = (glyph(&card.icon), tint(card));
        // Closed there is room for one of them.
        let logo = card.logo.as_ref().filter(|_| card.icon.is_empty());
        match self.form {
            // Nobody sees it then.
            Form::Hidden | Form::Bar(_) | Form::Wings(..) | Form::Step if !card.live => Ok(()),
            Form::Hidden | Form::Bar(_) | Form::Wings(..) | Form::Step => self.bubble.redraw(ui, |c| {
                let middle = (PILL / 2.0, PILL / 2.0);
                if let Some(logo) = logo {
                    return parts::logo(ui, c, logo, middle, 24.0);
                }
                c.disc(middle, 12.0, &c.color(tint, 0.22)?);
                tinted(c, glyph, middle, 17.0, tint, 1.0)
            }),
            Form::Compact => self.pill.redraw(ui, |c| {
                let at = (PILL / 2.0 + 1.0, PILL / 2.0);
                match logo {
                    Some(logo) => parts::logo(ui, c, logo, at, 22.0)?,
                    None => tinted(c, glyph, at, 20.0, tint, 1.0)?,
                }
                let right = if !card.badge.is_empty() {
                    let bw = c.text.width(&card.badge, style(12.0, 700.0, Align::Right))? + 6.0;
                    let bx = COMPACT - 10.0 - bw;
                    c.text.draw(c.dc, &card.badge, style(12.0, 700.0, Align::Right), (bx, 0.0, bw, PILL), &c.color(tint, 0.95)?)?;
                    bx - 8.0
                } else {
                    COMPACT - 20.0
                };
                let area = (PILL + 4.0, 0.0, (right - (PILL + 4.0)).max(20.0), PILL);
                c.text.draw(c.dc, &card.bar, style(14.0, 600.0, Align::Left), area, &c.white(0.95)?)
            }),
            Form::Expanded => {
                if size != self.size {
                    self.size = size;
                    self.card.resize(ui, size)?;
                    self.card.visual.SetOffset(ui.v3((self.from, 0.0)))?;
                }
                let p = plan(card, size.0, self.deck.long);
                let deep = (tint.0 * 0.25, tint.1 * 0.25, tint.2 * 0.25);
                for (i, key) in self.keys.iter_mut().enumerate() {
                    let Some((action, area)) = card.actions.get(i).zip(p.buttons.get(i)) else {
                        key.hide()?;
                        continue;
                    };
                    key.write(ui, self.from, *area, |c| {
                        if busy() {
                            c.pill((0.0, 0.0, area.2, area.3), &c.color(deep, 0.85)?);
                        }
                        let inner = (10.0, 0.0, area.2 - 20.0, area.3);
                        c.text.draw(c.dc, &action.label, style(13.0, 600.0, Align::Center), inner, &c.white(0.95)?)
                    })?;
                }
                // In a theme as light as paper, what is written has to be dark.
                let ink = if on_paper() { (tint.0 * 0.5, tint.1 * 0.5, tint.2 * 0.5) } else { tint };
                let all = &self.deck.cards;
                self.card.redraw(ui, |c| {
                    let at = (PAD + 21.0, 42.0);
                    if let Some(logo) = &card.logo {
                        parts::logo(ui, c, logo, at, 42.0)?;
                    } else {
                        c.disc(at, 21.0, &c.color(tint, 0.2)?);
                        tinted(c, glyph, at, 24.0, tint, 1.0)?;
                    }
                    if card.logo.is_some() && !card.icon.is_empty() {
                        // How things are, on the corner of the logo.
                        let corner = (at.0 + 18.0, at.1 + 18.0);
                        c.disc(corner, 10.5, &c.color(deep, 1.0)?);
                        tinted(c, glyph, corner, 14.0, tint, 1.0)?;
                    }
                    // Always there, so no card passes for one of the island's own.
                    let name = format!("{} \u{b7} {}", tr("Plugin"), card.name);
                    c.text.draw(c.dc, &name, style(12.0, 560.0, Align::Left), p.name, &c.white(0.5)?)?;
                    c.text.draw(c.dc, &card.title, style(16.0, 620.0, Align::Left), p.title, &c.white(1.0)?)?;
                    if let Some(area) = p.badge {
                        c.text.draw(c.dc, &card.badge, style(12.5, 700.0, Align::Right), area, &c.color(tint, 0.95)?)?;
                    }
                    if let Some(area) = p.text {
                        c.text.draw(c.dc, &card.text, style(14.0, 500.0, Align::Left), area, &c.color(ink, 1.0)?)?;
                    }
                    for (line, area) in card.lines.iter().zip(&p.lines) {
                        c.text.draw(c.dc, line, style(13.0, 480.0, Align::Left), *area, &c.white(0.62)?)?;
                    }
                    if let Some(area) = p.long {
                        c.text.page(c.dc, &card.long, BODY, area, self.deck.read, &c.white(0.85)?)?;
                        // Left of the dots.
                        thumb(c, area.1, area.3, self.deck.long, self.deck.read, size.0 - 6.0)?;
                    }
                    if let Some(area) = p.progress {
                        // The number is at its end, not above it, where the text is.
                        let long = area.2 - 44.0;
                        c.pill((area.0, area.1, long, 6.0), &c.white(0.10)?);
                        c.pill((area.0, area.1, (long * card.progress).max(6.0), 6.0), &c.color(tint, 0.9)?);
                        let pct = format!("{}%", (card.progress * 100.0).round() as i32);
                        c.text.draw(c.dc, &pct, style(11.0, 700.0, Align::Right), (area.0 + area.2 - 40.0, area.1 - 4.0, 40.0, 14.0), &c.white(0.72)?)?;
                    }
                    // Dots down the right side tell of the others.
                    if (2..=8).contains(&all.len()) {
                        let top = size.1 / 2.0 - (all.len() - 1) as f32 * 4.5;
                        for (i, other) in all.iter().enumerate() {
                            let ink = c.white(if other.0 == self.deck.now { 0.9 } else { 0.3 })?;
                            c.disc((size.0 - 11.0, top + i as f32 * 9.0), 2.2, &ink);
                        }
                    }
                    Ok(())
                })
            }
        }
    }
}

impl Activity for Plugins {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, self.tall()) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        self.form = form;
        if form != Form::Expanded {
            self.deck.close();
        }
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if (self.from, self.wide_card) == (col.from, col.width) {
            return Ok(());
        }
        (self.from, self.wide_card) = (col.from, col.width);
        // Drawn at its new place next.
        self.size = (0.0, 0.0);
        self.draw(ui)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn bead(&self) -> Option<&Bead> {
        self.keys.iter().find(|k| k.held())
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        Ok(match what {
            // Everywhere else it can be dragged.
            Pointer::Down => {
                let all = self.deck.card().map_or(vec![], |c| plan(c, self.wide_card, self.deck.long).buttons);
                if let Some(at) = all.iter().position(|b| inside(*b, x, y)) {
                    self.keys[at].press_on(ui, all[at])?;
                }
                self.deck.press(self.wide_card, x, y)
            }
            Pointer::Move => false,
            Pointer::Up => match self.deck.release(self.wide_card, x, y) {
                Some((id, action)) => {
                    let all = self.deck.card().map_or(&[][..], |c| &c.actions);
                    match all.iter().find(|a| a.id == action && !a.url.is_empty()) {
                        Some(link) => crate::launch::web(&link.url),
                        None => plugins::click(&id, &action),
                    }
                    true
                }
                None => match self.deck.link(x, y) {
                    Some(link) => {
                        crate::launch::web(&link);
                        true
                    }
                    None => false,
                },
            },
        })
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        if self.deck.read(by) {
            // So that the end of the text does not lead on to the next card at once.
            self.turned = Some(Instant::now());
            self.draw(ui)?;
            return Ok(true);
        }
        // The rest of a long swipe.
        if self.turned.is_some_and(|at| at.elapsed() < REST) {
            return Ok(true);
        }
        let way = if by > 0.0 { 1 } else { -1 };
        let there = self.deck.at().and_then(|at| at.checked_add_signed(way)).is_some_and(|at| at < self.deck.cards.len());
        if !there {
            self.scrolled = 0.0;
            return Ok(false);
        }
        self.scrolled = if self.scrolled * by < 0.0 { by } else { self.scrolled + by };
        if self.scrolled.abs() >= TURN && self.deck.turn(way) {
            self.scrolled = 0.0;
            self.turned = Some(Instant::now());
            self.draw(ui)?;
        }
        Ok(true)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, buttons: &[&str]) -> Card {
        let actions = buttons.iter().map(|b| Action { id: b.to_string(), label: b.to_string(), url: String::new() }).collect();
        Card { title: title.into(), actions, ..Default::default() }
    }

    fn deck(cards: &[(&str, Card)]) -> Deck {
        let mut d = Deck::default();
        for (id, card) in cards {
            assert!(d.put(id, Some(card.clone())));
        }
        d
    }

    fn middle(a: Area) -> (f32, f32) {
        (a.0 + a.2 / 2.0, a.1 + a.3 / 2.0)
    }

    #[test]
    fn nothing_on_a_card_overlaps_or_sticks_out() {
        let long = "a label of 24 characters";
        for width in [W / 2.0 + 80.0, W, 700.0] {
            for (text, lines, buttons) in [("", 0, vec![]), ("x", 0, vec!["a"]), ("", 2, vec![long; 3]), ("x", 2, vec![long, "b", "打开设置"])] {
                let more = if lines == 2 { "more" } else { "" };
                let c = Card { text: text.into(), long: more.into(), lines: vec!["l".into(); lines], ..card("t", &buttons) };
                let p = plan(&c, width, 900.0);
                // As high as the window that it is drawn in, at most.
                assert!(p.tall < 390.0 && p.long.is_some() == (lines == 2));
                assert_eq!((p.lines.len(), p.buttons.len()), (lines, buttons.len()));
                let rows: Vec<Area> = [p.name, p.title].into_iter().chain(p.text).chain(p.lines).chain(p.long).chain(p.buttons.first().copied()).collect();
                assert!(rows.windows(2).all(|r| r[0].1 + r[0].3 <= r[1].1), "{rows:?}");
                assert!(p.buttons.windows(2).all(|b| b[0].0 + b[0].2 <= b[1].0));
                let all = rows.iter().chain(&p.buttons);
                all.for_each(|a| assert!(a.0 + a.2 <= width - PAD + 0.1 && a.1 + a.3 <= p.tall - FOOT + 0.1));
            }
        }
    }

    #[test]
    fn a_button_acts_only_when_pressed_and_let_go_on() {
        let mut d = deck(&[("p", card("t", &["one", "two"]))]);
        let at: Vec<_> = plan(d.card().unwrap(), W, 0.0).buttons.into_iter().map(middle).collect();
        let (one, two) = (at[0], at[1]);
        assert!(d.press(W, one.0, one.1));
        assert_eq!(d.release(W, one.0, one.1), Some(("p".into(), "one".into())));
        // Let go twice.
        assert_eq!(d.release(W, one.0, one.1), None);
        // A swipe that ends on it, and a press that leaves it.
        assert!(!d.press(W, 5.0, 5.0));
        assert_eq!(d.release(W, one.0, one.1), None);
        for to in [two, (5.0, 5.0)] {
            assert!(d.press(W, one.0, one.1));
            assert_eq!(d.release(W, to.0, to.1), None);
        }
        // Another button came in its place.
        assert!(d.press(W, one.0, one.1));
        d.put("p", Some(card("t", &["delete"])));
        assert_eq!(d.release(W, one.0, one.1), None);
    }

    #[test]
    fn a_link_opens_on_a_click_beside_the_buttons_only() {
        let link = || Card { url: "https://a.com".into(), ..card("t", &["one"]) };
        let mut d = deck(&[("p", link())]);
        let (x, y) = middle(plan(d.card().unwrap(), W, 0.0).buttons[0]);
        let mut click = |from: (f32, f32), to: (f32, f32)| {
            d.press(W, from.0, from.1);
            assert_eq!(d.release(W, to.0, to.1).is_some(), from == (x, y) && to == from);
            d.link(to.0, to.1).is_some()
        };
        assert!(click((90.0, 30.0), (92.0, 31.0)));
        // A swipe, a button, and a press that leaves one.
        assert!(!click((90.0, 30.0), (150.0, 30.0)));
        assert!(!click((x, y), (x, y)));
        assert!(!click((x, y), (90.0, 30.0)));
        // Let go without a press here.
        assert_eq!(d.link(90.0, 30.0), None);
        d.put("p", Some(card("t", &[])));
        d.press(W, 90.0, 30.0);
        assert_eq!(d.link(90.0, 30.0), None);
    }

    #[test]
    fn one_card_at_a_time() {
        let mut d = deck(&[("b", card("B", &[])), ("a", card("A", &[]))]);
        assert_eq!(d.card().unwrap().title, "B");
        assert!(!d.turn(1));
        assert!(d.turn(-1));
        assert_eq!(d.card().unwrap().title, "A");
        assert!(!d.turn(-1));
        // The same card again is no news.
        assert!(!d.put("a", Some(card("A", &[]))));
        // One that goes makes room for another.
        assert!(d.put("a", None));
        assert_eq!(d.card().unwrap().title, "B");
        assert!(d.put("b", None) && !d.put("b", None));
        assert_eq!(d.card(), None);
    }

    #[test]
    fn a_long_text_scrolls_to_its_end_and_starts_anew() {
        let long = |text: &str| Card { long: text.into(), ..card("t", &[]) };
        let mut d = deck(&[("a", long("one")), ("b", card("B", &[]))]);
        d.long = READ + 50.0;
        assert!(d.read(30.0) && d.read(30.0) && !d.read(30.0));
        assert_eq!(d.read, 50.0);
        // The same text with something else on the card stays where it is.
        d.put("a", Some(Card { icon: "mic".into(), ..long("one") }));
        assert_eq!(d.read, 50.0);
        d.put("a", Some(long("two")));
        assert_eq!(d.read, 0.0);
        assert!(d.read(10.0) && d.read(-99.0) && !d.read(-1.0));
        assert!(d.read(10.0) && d.turn(1));
        assert_eq!(d.read, 0.0);
    }

    #[test]
    fn the_closed_island_shows_the_one_that_asked() {
        let live = Card { live: true, ..card("L", &[]) };
        let mut d = deck(&[("a", card("A", &[])), ("l", live)]);
        assert_eq!(d.card().unwrap().title, "A");
        d.close();
        assert_eq!(d.card().unwrap().title, "L");
    }

    #[test]
    fn a_dark_colour_is_made_visible() {
        let c = Card { tint: Some([0, 0, 0]), ..Default::default() };
        let (r, g, b) = tint(&c);
        assert!(r > 0.55 && g > 0.55 && b > 0.55);
        assert_eq!(tint(&Card::default()), SKY);
    }
}
