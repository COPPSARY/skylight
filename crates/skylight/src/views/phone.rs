//! The code that a phone scans, the question whether to let it in, and what it
//! sends. On the card of the shelf, in place of what is on it.

use super::keys::Key;
use super::parts::icon;
use super::shelf::{holds, Area, BUTTON, FOOT, HEAD, PAD};
use super::{key, Target};
use crate::i18n::{fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::sources::phone::{Moving, Stage};
use crate::ui::{Canvas, Ui};
use qrcodegen::{QrCode, QrCodeEcc};
use windows::core::Result;

/// Side of the code, with the white around it.
const CODE: f32 = 200.0;
const GAP: f32 = 16.0;
const BETWEEN: f32 = 8.0;
/// Height of the whole card.
pub const TALL: f32 = HEAD + CODE + FOOT;
/// White around the code, in dots of it. The rest of the card adds to that.
const EDGE: i32 = 2;

/// What can be pressed.
#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub enum Press {
    Back,
    /// Show a new code.
    Start,
    /// Have the system let phones in.
    Permit,
    Copy,
    LetIn,
    Stop,
}

#[derive(Default)]
pub struct Panel {
    /// In place of the tiles.
    pub shown: bool,
    /// None while no phone is wanted.
    pub stage: Option<Stage>,
    code: Option<QrCode>,
    copied: bool,
}

/// Everything that can be pressed, and what is written on it. The one that is
/// meant most is last.
fn spots(width: f32, stage: &Stage) -> Vec<(Press, &'static str, Area)> {
    let mut all = vec![(Press::Back, "", (PAD - 8.0, 8.0, 34.0, 32.0))];
    let low = TALL - FOOT - BUTTON;
    if matches!(stage, Stage::Code(_)) {
        // Beside the code, one above the other.
        let (x, w) = (PAD + CODE + GAP, width - PAD * 2.0 - CODE - GAP);
        all.push((Press::Copy, tr("Copy link"), (x, low - BUTTON - BETWEEN, w, BUTTON)));
        all.push((Press::Stop, tr("Stop"), (x, low, w, BUTTON)));
        return all;
    }
    let (first, second) = match stage {
        Stage::Knock(..) => (Some((Press::Start, tr("Refuse"))), Some((Press::LetIn, tr("Allow")))),
        Stage::Closed(_) => (Some((Press::Stop, tr("Not now"))), Some((Press::Permit, tr("Allow")))),
        Stage::Trouble(_) | Stage::Over => (None, Some((Press::Start, tr("Show a new code")))),
        Stage::In(..) => (Some((Press::Stop, tr("Stop"))), None),
        Stage::Starting | Stage::Asking | Stage::Code(_) => (None, None),
    };
    let these: Vec<_> = first.into_iter().chain(second).collect();
    let w = (width - PAD * 2.0 - BETWEEN * these.len().saturating_sub(1) as f32) / these.len().max(1) as f32;
    all.extend(these.into_iter().enumerate().map(|(i, (press, said))| (press, said, (PAD + i as f32 * (w + BETWEEN), low, w, BUTTON))));
    all
}

/// How fast it comes, in the unit that networks are sold in.
fn pace(speed: u64) -> String {
    let bits = speed as f64 * 8.0 / 1e6;
    if bits < 9.95 { format!("{bits:.1} Mbps") } else { format!("{bits:.0} Mbps") }
}

/// How long the rest of a file takes, once that can be told.
fn rest(m: &Moving) -> Option<String> {
    let left = m.size.saturating_sub(m.done) / m.speed.filter(|s| *s > 0)?;
    Some(if left < 60 { fill(tr("{} s left"), &[("", &left.max(1))]) } else { fill(tr("{} min left"), &[("", &left.div_ceil(60))]) })
}

/// A number of bytes, short enough to be read as it changes.
fn size(bytes: u64) -> String {
    let (mut n, mut unit) = (bytes as f64, 0);
    while n >= 999.5 && unit < 3 {
        n /= 1000.0;
        unit += 1;
    }
    let unit_name = ["B", "KB", "MB", "GB"][unit];
    if unit > 0 && n < 99.95 { format!("{n:.1} {unit_name}") } else { format!("{n:.0} {unit_name}") }
}

fn part(done: u64, size: u64) -> f32 {
    if size == 0 { 1.0 } else { (done as f64 / size as f64).clamp(0.0, 1.0) as f32 }
}

impl Panel {
    /// Something changed. True if the user has to see it.
    pub fn set(&mut self, stage: Stage) -> bool {
        self.code = match &stage {
            Stage::Code(address) => QrCode::encode_text(address, QrCodeEcc::Medium).ok(),
            _ => None,
        };
        self.copied = false;
        let knocks = matches!(stage, Stage::Knock(..));
        self.shown |= knocks;
        // It ended while nobody looked.
        self.stage = (self.shown || !matches!(stage, Stage::Over)).then_some(stage);
        knocks
    }

    /// Whether a phone could send something now.
    pub fn runs(&self) -> bool {
        matches!(self.stage, Some(Stage::Code(_) | Stage::Knock(..) | Stage::In(..)))
    }

    /// Whether one was let in.
    pub fn joined(&self) -> bool {
        matches!(self.stage, Some(Stage::In(..)))
    }

    /// What its button on the shelf says.
    pub fn says(&self) -> String {
        match &self.stage {
            Some(Stage::In(_, Some(m), _)) => format!("{}%", (part(m.done, m.size) * 100.0) as u32),
            // Next to the name of the shelf there is not much room.
            Some(Stage::In(name, None, _)) if name.chars().count() > 15 => format!("{}\u{2026}", name.chars().take(14).collect::<String>().trim_end()),
            Some(Stage::In(name, None, _)) => name.clone(),
            _ => tr("Phone").into(),
        }
    }

    /// Whether the island has to stay open, as the user has the phone in hand.
    pub fn waits(&self) -> bool {
        self.shown && matches!(self.stage, Some(Stage::Starting | Stage::Asking | Stage::Code(_) | Stage::Knock(..)))
    }

    /// How far the file is that comes in.
    pub fn progress(&self) -> Option<f32> {
        match &self.stage {
            Some(Stage::In(_, Some(m), _)) => Some(part(m.done, m.size)),
            _ => None,
        }
    }

    /// The button on the shelf was pressed. True if a new code is needed.
    pub fn open(&mut self) -> bool {
        self.shown = true;
        let new = !self.runs() && !matches!(self.stage, Some(Stage::Starting | Stage::Asking));
        if new {
            self.stage = Some(Stage::Starting);
        }
        new
    }

    /// What was pressed, and where that is.
    pub fn at(&self, width: f32, x: f32, y: f32) -> Option<(Press, Area)> {
        let all = spots(width, self.stage.as_ref().unwrap_or(&Stage::Starting));
        all.into_iter().find(|(.., area)| holds(*area, x, y)).map(|(press, _, area)| (press, area))
    }

    /// The same as something to press. Whoever knocks belongs to it, so that nobody
    /// else is let in should another phone knock while it is held.
    pub fn target(&self, width: f32, x: f32, y: f32) -> Option<Target> {
        self.at(width, x, y).map(|(press, area)| Target { key: self.key(press), ..Target::new(area, ()) })
    }

    fn key(&self, press: Press) -> u64 {
        match &self.stage {
            Some(Stage::Knock(name, digits)) => key((press, name, digits)),
            _ => key(press),
        }
    }

    /// Its buttons as they are now.
    pub fn keys(&self, width: f32) -> Vec<Key> {
        let stage = self.stage.as_ref().unwrap_or(&Stage::Starting);
        let some = spots(width, stage).into_iter().filter(|s| s.0 != Press::Back);
        some.map(|(press, said, area)| {
            let first = matches!(press, Press::LetIn | Press::Permit | Press::Start) && !matches!((press, stage), (Press::Start, Stage::Knock(..)));
            let said = if press == Press::Copy && self.copied { tr("Copied") } else { said };
            Key { first, ..Key::word(self.key(press), area, said) }
        }).collect()
    }

    /// Follows a press, and gives what is to be done elsewhere.
    pub fn press(&mut self, what: Press) -> Option<Press> {
        match what {
            // A phone that is in goes on. A code that nobody sees is not needed.
            Press::Back => {
                self.shown = false;
                if matches!(self.stage, Some(Stage::In(..))) {
                    return None;
                }
                self.stage = None;
                Some(Press::Stop)
            }
            Press::Stop => {
                (self.shown, self.stage) = (false, None);
                Some(what)
            }
            Press::Start | Press::Permit => {
                self.stage = Some(Stage::Starting);
                Some(what)
            }
            Press::Copy => {
                self.copied = true;
                Some(what)
            }
            Press::LetIn => Some(what),
        }
    }

    pub fn draw(&self, ui: &Ui, c: &Canvas, width: f32) -> Result<()> {
        let stage = self.stage.as_ref().unwrap_or(&Stage::Starting);
        icon(c, &icons::BACK, (PAD + 7.0, 24.0), 19.0, 0.85)?;
        let wide = width - PAD * 2.0;
        c.text.draw(c.dc, tr("Connect a phone"), style(14.0, 650.0, Align::Left), (PAD + 24.0, 14.0, wide - 24.0, 20.0), &c.white(0.95)?)?;
        // In the middle, from here down.
        let line = |text: &str, y: f32, large: bool| {
            let look = if large { style(16.0, 620.0, Align::Center) } else { style(13.5, 500.0, Align::Center) };
            c.text.wrap(c.dc, text, look, (PAD + 8.0, y, wide - 16.0, 80.0), &c.white(if large { 0.95 } else { 0.6 })?)
        };
        match stage {
            Stage::Starting => {}
            Stage::Asking => line(tr("Windows asks you now"), 118.0, true)?,
            Stage::Closed(refused) => {
                line(if *refused { tr("Phones are still not let in") } else { tr("Let phones reach this computer?") }, 66.0, true)?;
                line(tr("Windows needs an administrator to allow it, once. Only devices on the same network can get through, and only while you connect one"), 94.0, false)?;
            }
            Stage::Code(_) => {
                self.draw_code(ui, c, (PAD, HEAD))?;
                let (x, w) = (PAD + CODE + GAP, wide - CODE - GAP);
                let said = tr("Scan this with the camera of your phone. Both have to be on the same Wi-Fi, and one that you trust");
                c.text.wrap(c.dc, said, style(13.5, 520.0, Align::Left), (x, HEAD, w, CODE - BUTTON * 2.0 - BETWEEN * 2.0), &c.white(0.75)?)?;
            }
            Stage::Knock(name, digits) => {
                line(&fill(tr("{} wants to send you files"), &[("", name)]), 54.0, true)?;
                c.text.draw(c.dc, digits, style(46.0, 700.0, Align::Center), (PAD, 84.0, wide, 60.0), &c.white(1.0)?)?;
                line(tr("Only allow it if your phone shows this number"), 154.0, false)?;
            }
            Stage::In(name, None, speed) => {
                self.draw_speed(ui, c, wide, *speed)?;
                line(&fill(tr("{} is connected"), &[("", name)]), 84.0, true)?;
                line(tr("Choose files on your phone"), 112.0, false)?;
            }
            Stage::In(_, Some(m), _) => {
                self.draw_speed(ui, c, wide, Some(m.speed.unwrap_or(0)))?;
                let name = c.text.fit(&m.name, style(16.0, 620.0, Align::Center), wide)?;
                c.text.draw(c.dc, &m.name, name, (PAD, 72.0, wide, 24.0), &c.white(0.95)?)?;
                let done = part(m.done, m.size);
                c.pill((PAD, 112.0, wide, 6.0), &c.white(0.16)?);
                c.pill((PAD, 112.0, (wide * done).max(6.0), 6.0), &c.white(0.92)?);
                line(&format!("{}%  \u{b7}  {} / {}", (done * 100.0) as u32, size(m.done), size(m.size)), 130.0, false)?;
                match m.speed {
                    Some(_) => line(&rest(m).unwrap_or_default(), 152.0, false)?,
                    None => line(tr("Nothing comes right now. Is the phone awake?"), 152.0, false)?,
                }
            }
            Stage::Trouble(why) => line(why, 108.0, true)?,
            Stage::Over => line(tr("The connection ended"), 108.0, true)?,
        }
        Ok(())
    }

    /// How fast the connection is, in a small field at the top right. It is always there.
    fn draw_speed(&self, ui: &Ui, c: &Canvas, wide: f32, speed: Option<u64>) -> Result<()> {
        // Not known before anything came.
        let Some(speed) = speed.filter(|s| *s > 0 || self.progress().is_some()) else { return Ok(()) };
        let (label, value) = (tr("Connection speed"), pace(speed));
        let (dim, bold) = (style(11.5, 520.0, Align::Left), style(12.5, 680.0, Align::Right));
        let (one, two) = (ui.text.width(label, dim)?.ceil() + 1.0, ui.text.width(&value, bold)?.ceil() + 1.0);
        let all = one + two + 30.0;
        let x = PAD + wide - all;
        c.pill((x, 11.0, all, 26.0), &c.white(0.1)?);
        c.text.draw(c.dc, label, dim, (x + 11.0, 11.0, one, 26.0), &c.white(0.6)?)?;
        c.text.draw(c.dc, &value, bold, (x + 19.0 + one, 11.0, two, 26.0), &c.white(0.95)?)
    }

    /// Black on white in every theme, as a camera needs it.
    fn draw_code(&self, ui: &Ui, c: &Canvas, (x, y): (f32, f32)) -> Result<()> {
        let Some(code) = &self.code else { return Ok(()) };
        c.card((x, y, CODE, CODE), 14.0, &c.color((1.0, 1.0, 1.0), 1.0)?);
        let n = code.size();
        // Whole dots of the screen, so that all are of one size.
        let dot = (CODE * ui.scale / (n + EDGE * 2) as f32).floor() / ui.scale;
        let from = ((CODE - dot * n as f32) / 2.0 * ui.scale).round() / ui.scale;
        let ink = c.color((0.0, 0.0, 0.0), 1.0)?;
        for row in 0..n {
            let mut col = 0;
            while col < n {
                let start = col;
                while col < n && code.get_module(col, row) {
                    col += 1;
                }
                if col > start {
                    // A little longer, so that no line shows between two rows.
                    let area = (x + from + start as f32 * dot, y + from + row as f32 * dot, (col - start) as f32 * dot, dot + 0.2);
                    c.card(area, 0.0, &ink);
                }
                col += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::EXPANDED_WIDTH as W;

    fn stages() -> Vec<Stage> {
        let moving = Moving { name: "a".into(), done: 1, size: 2, speed: None };
        vec![
            Stage::Starting, Stage::Closed(true), Stage::Asking, Stage::Code("a".into()), Stage::Knock("a".into(), "1234".into()),
            Stage::In("a".into(), None, Some(9)), Stage::In("a".into(), Some(moving), None), Stage::Trouble("a"), Stage::Over,
        ]
    }

    #[test]
    fn it_fits_and_nothing_overlaps() {
        assert!(TALL < crate::window::CANVAS.1 - 40.0);
        for stage in stages() {
            for width in [W, W * 1.4] {
                let all = spots(width, &stage);
                for (i, (press, _, a)) in all.iter().enumerate() {
                    assert!(a.0 >= 0.0 && a.0 + a.2 <= width - PAD + 0.1 && a.1 + a.3 <= TALL && a.2 > 60.0 || *press == Press::Back, "{stage:?} {a:?}");
                    for (_, _, b) in &all[i + 1..] {
                        assert!(a.0 + a.2 <= b.0 + 0.1 || a.1 + a.3 <= b.1 + 0.1, "{stage:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_longest_address_can_be_scanned() {
        let mut panel = Panel::default();
        panel.set(Stage::Code(format!("http://192.168.100.100:47810/#{}", "f".repeat(32))));
        let dots = panel.code.as_ref().unwrap().size() + EDGE * 2;
        assert!(CODE / dots as f32 >= 4.0, "{dots}");
    }

    #[test]
    fn a_phone_that_knocks_is_always_seen() {
        let mut panel = Panel::default();
        assert!(panel.open() && panel.waits() && !panel.open());
        assert!(!panel.set(Stage::Code("a".into())) && panel.waits() && panel.runs());
        assert!(panel.set(Stage::Knock("a".into(), "1".into())));
        assert_eq!(panel.press(Press::LetIn), Some(Press::LetIn));
        panel.set(Stage::In("a".into(), Some(Moving { name: "a".into(), done: 1, size: 4, speed: None }), None));
        // It goes on while the shelf is looked at.
        assert_eq!((panel.press(Press::Back), panel.shown, panel.runs(), panel.progress()), (None, false, true, Some(0.25)));
        assert!(!panel.open() && panel.shown);
        assert_eq!((panel.press(Press::Stop), panel.runs()), (Some(Press::Stop), false));
        // A code that nobody sees any more does not stay.
        panel.open();
        panel.set(Stage::Code("a".into()));
        assert_eq!((panel.press(Press::Back), panel.runs()), (Some(Press::Stop), false));
    }

    #[test]
    fn another_phone_is_never_let_in_by_a_press_for_the_one_before() {
        let mut panel = Panel::default();
        panel.set(Stage::Knock("a".into(), "1111".into()));
        let allow = spots(W, panel.stage.as_ref().unwrap()).into_iter().find(|s| s.0 == Press::LetIn).unwrap().2;
        let on = |panel: &Panel| panel.target(W, allow.0 + 5.0, allow.1 + 5.0).unwrap().key;
        let before = on(&panel);
        assert_eq!(on(&panel), before);
        panel.set(Stage::Knock("a".into(), "2222".into()));
        assert_ne!(on(&panel), before);
        // Each button on the card is one that can be pressed there.
        for stage in stages() {
            panel.set(stage);
            for k in panel.keys(W) {
                assert_eq!(panel.target(W, k.area.0 + k.area.2 / 2.0, k.area.1 + 3.0).unwrap().key, k.id);
            }
        }
    }

    #[test]
    fn sizes_and_times_are_short() {
        assert_eq!([size(0), size(999), size(1500), size(5_000_000_000), size(123_456_789)], ["0 B", "999 B", "1.5 KB", "5.0 GB", "123 MB"]);
        let left = |speed| rest(&Moving { name: "a".into(), done: 0, size: 100_000_000, speed });
        assert_eq!([left(Some(25_000_000)), left(Some(1_000_000))].map(Option::unwrap), ["4 s left", "2 min left"]);
        assert_eq!([left(Some(0)), left(None)], [None, None]);
    }

    #[test]
    fn the_speed_is_in_the_unit_of_networks() {
        assert_eq!([pace(500_000), pace(1_249_000), pace(25_000_000)], ["4.0 Mbps", "10 Mbps", "200 Mbps"]);
        assert_eq!((part(0, 0), part(1, 4), part(9, 4)), (1.0, 0.25, 1.0));
    }
}
