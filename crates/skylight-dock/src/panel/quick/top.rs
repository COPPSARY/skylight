//! The pane above the grid, with what matters now. What plays has all of it, or one of
//! two rows on it.

use super::*;
use crate::panel::now::{cards, Now, MOST as ROWS};
use crate::parts::Words;

/// What plays, when nothing else is there.
const SONG: f32 = 126.0;
const ROW: f32 = 60.0;
const EDGE: f32 = 4.0;
/// A picture on a row, and where its words begin.
const SMALLER: f32 = 40.0;
const TEXT_AT: f32 = 68.0;
const ROW_NAME: Style = style(13.5, 620.0, Align::Left);
const ACT: (f32, f32) = (84.0, 32.0);

pub struct Top {
    pub sheet: Sheet,
    pub keys: Vec<Round>,
    /// The buttons of the rows.
    pub acts: Vec<Round>,
    cover: SpriteVisual,
    icon: SpriteVisual,
    pictured: (bool, bool),
    pub now: Vec<Now>,
    pub on: bool,
    pub high: f32,
}

fn high(now: &[Now]) -> f32 {
    if now.len() < 2 && now.iter().all(|n| *n == Now::Song) { SONG } else { EDGE * 2.0 + ROW * now.len() as f32 }
}

fn row(i: usize) -> f32 {
    EDGE + ROW * i as f32
}

/// Where back, play and next are: in the middle of all of it, or at the end of a row.
fn key(i: usize, side: f32, on_row: Option<usize>) -> Area {
    let i = i as f32;
    let (x, y) = on_row.map_or((WIDE / 2.0 + (i - 1.0) * 66.0, 101.0), |r| (WIDE - PAD - 17.0 - (2.0 - i) * 38.0, row(r) + ROW / 2.0));
    far((x - side / 2.0, y - side / 2.0, side, side))
}

fn clock(seconds: i64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// How something other than what plays is told: its sign, what it is and how it is.
fn says(n: Now, k: &Known) -> Option<(char, String, String)> {
    Some(match n {
        Now::Call => {
            let c = k.call.as_ref()?;
            ('\u{e717}', c.name.clone(), if k.mic == Some(true) { format!("{}, muted", clock(c.since)) } else { clock(c.since) })
        }
        Now::Ears => {
            let e = k.ears.as_ref()?;
            let parts = [("Left", e.left), ("Right", e.right), ("Case", e.case)];
            let all: Vec<String> = parts.iter().filter_map(|(n, l)| l.map(|l| format!("{n} {l}%"))).collect();
            let state = if !all.is_empty() { all.join("  ") } else { e.whole.map_or("Connected".into(), |l| format!("Battery {l}%")) };
            ('\u{e7f6}', e.name.clone(), state)
        }
        Now::Low => {
            let left = k.status.battery?.0;
            let time = k.left.filter(|m| *m > 0).map(|m| if m < 60 { format!(", about {m} min") } else { format!(", about {} h {} min", m / 60, m % 60) });
            (k.status.battery_sign()?, "Battery is low".into(), format!("{left}% left{}", time.unwrap_or_default()))
        }
        Now::Holds => ('\u{e7f4}', "Screen stays on".into(), "An app asks for it".into()),
        Now::Song => return None,
    })
}

/// What is written on the button of a row.
fn act(n: Now, k: &Known) -> Option<&'static str> {
    match n {
        Now::Call if k.mic.is_some() => Some(if k.mic == Some(true) { "Unmute" } else { "Mute" }),
        Now::Low => Some("Saver"),
        _ => None,
    }
}

impl Top {
    pub fn new(ui: &Ui, root: &ContainerVisual, known: &Known) -> Result<Self> {
        let now = cards(known, &[]);
        let high = high(&now);
        let sheet = Sheet::new(ui, root, (0.0, 0.0, WIDE, high))?;
        // Play is a little larger than what is beside it.
        let mut keys = vec![];
        for (i, side) in [34.0, 38.0, 34.0].into_iter().enumerate() {
            let r = Round::new(ui, (['\u{e892}', '\u{e768}', '\u{e893}'][i], if i == 1 { 18.0 } else { 15.0 }), key(i, side, None))?.bare()?;
            sheet.face.Children()?.InsertAtTop(&r.root)?;
            keys.push(r);
        }
        let mut acts = vec![];
        for i in 0..ROWS {
            let at = far((WIDE - PAD - ACT.0, row(i) + (ROW - ACT.1) / 2.0, ACT.0, ACT.1));
            let r = Round::new(ui, (' ', 10.0), at)?.hued(known.hues());
            sheet.face.Children()?.InsertAtTop(&r.root)?;
            acts.push(r);
        }
        let picture = |side: f32, round: f32| -> Result<SpriteVisual> {
            let v = ui.c.CreateSpriteVisual()?;
            v.SetSize(ui.v2((side, side)))?;
            let g = ui.c.CreateRoundedRectangleGeometry()?;
            g.SetSize(ui.v2((side, side)))?;
            g.SetCornerRadius(ui.v2((round, round)))?;
            v.SetClip(&ui.c.CreateGeometricClipWithGeometry(&g)?)?;
            v.SetIsVisible(false)?;
            sheet.face.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let (cover, icon) = (picture(COVER, 10.0)?, picture(16.0, 4.0)?);
        icon.SetOffset(ui.v3((AROUND + PAD, AROUND + 14.0)))?;
        let mut me = Self { sheet, keys, acts, cover, icon, pictured: (false, false), now, on: false, high };
        me.lay(ui)?;
        Ok(me)
    }

    /// Its upper end, above a pane that begins at `top`.
    pub fn y(&self, top: f32) -> f32 {
        top - GAP - self.high
    }

    fn song_row(&self) -> Option<usize> {
        self.now.iter().position(|n| *n == Now::Song).filter(|_| self.now.len() > 1)
    }

    /// Puts the buttons and the picture where they belong now.
    fn lay(&mut self, ui: &Ui) -> Result<()> {
        let (at, song) = (self.song_row(), self.now.contains(&Now::Song));
        for (i, r) in self.keys.iter_mut().enumerate() {
            r.at = key(i, r.at.2, at);
            r.root.SetOffset(ui.v3((r.at.0, r.at.1)))?;
            r.root.SetIsVisible(song)?;
        }
        let (x, y, side) = at.map_or((WIDE - PAD - COVER, PAD, COVER), |r| (PAD, row(r) + (ROW - SMALLER) / 2.0, SMALLER));
        self.cover.SetOffset(ui.v3((AROUND + x, AROUND + y)))?;
        self.cover.SetScale(Vector3 { x: side / COVER, y: side / COVER, z: 1.0 })
    }

    pub fn spots(&self, k: &Known, top: f32) -> Vec<Spot> {
        if !self.on {
            return vec![];
        }
        let y = self.y(top);
        let own = |r: &Round, what| Spot { at: (r.at.0 - AROUND, r.at.1 - AROUND + y, r.at.2, r.at.3), round: r.at.3 / 2.0, what };
        let mut all = vec![];
        if self.now.contains(&Now::Song) {
            all.extend(self.keys.iter().enumerate().map(|(i, r)| own(r, What::Key(i))));
        }
        for (i, n) in self.now.iter().enumerate() {
            if act(*n, k).is_some() {
                all.push(own(&self.acts[i], What::Act(i)));
            }
            let whole = (8.0, y + row(i) + 3.0, WIDE - 16.0, ROW - 6.0);
            match n {
                Now::Song if self.now.len() == 1 => all.push(Spot { at: (8.0, y + 8.0, WIDE - 16.0, 72.0), round: 16.0, what: What::Song }),
                Now::Song => all.push(Spot { at: whole, round: 14.0, what: What::Song }),
                Now::Holds => {}
                _ => all.push(Spot { at: whole, round: 14.0, what: What::Now(i) }),
            }
        }
        all
    }
}

impl Board {
    /// Finds out which cards there are now. Those that are seen stay where they are.
    pub(super) fn stack(&mut self, ui: &Ui) -> Result<()> {
        let old: &[Now] = if self.shown_yet { &self.song.now } else { &[] };
        let now = cards(&self.known, old);
        if now == self.song.now {
            return Ok(());
        }
        // Without any it fades away as it was.
        if !now.is_empty() {
            self.song.high = high(&now);
            let h = ui.px(self.song.high).round();
            if self.song.on && self.shown_yet {
                ui.glide(&self.song.sheet.glass.at, "H", h)?;
            } else {
                // A glide from before would win over a new value.
                ui.ease(&self.song.sheet.glass.at, "H", h, 1)?;
            }
        }
        self.song.now = now;
        self.song.lay(ui)
    }

    pub(super) fn see_song(&mut self, ui: &Ui) -> Result<()> {
        let Some(look) = self.look.filter(|_| self.song.on) else { return Ok(()) };
        let (at, (x, y)) = (self.on_screen(self.panes()[1]), self.origin());
        let origin = (x, y + (self.song.y(self.plan.top) * self.scale).round() as i32);
        self.song.sheet.glass.see(ui, self.shot.as_ref().map(|s| s.part(at)).as_ref(), origin, at, look).map(|_| ())
    }

    pub(super) fn draw_song(&mut self, ui: &Ui, ink: Rgb) -> Result<()> {
        let on = !self.song.now.is_empty();
        if on && !self.song.on {
            self.song.on = true;
            self.see_song(ui)?;
            self.song.on = false;
        }
        let k = &self.known;
        let s = &mut self.song;
        if std::mem::replace(&mut s.on, on) != on && self.shown_yet && self.edit.is_none() {
            if on {
                ui.rise(&s.sheet.group, 0)?;
            } else {
                ui.ease(&s.sheet.group, "Opacity", 0.0, 160)?;
                ui.zoom(&s.sheet.group, 0.94, CALM)?;
            }
        }
        if !on {
            return Ok(());
        }
        let song = k.song.as_ref().filter(|_| s.now.contains(&Now::Song));
        if let Some(song) = song {
            s.keys[1].sign(if song.playing { '\u{e769}' } else { '\u{e768}' });
            for key in &mut s.keys {
                key.dress(ui, ink, false)?;
            }
        }
        for (i, r) in s.acts.iter_mut().enumerate() {
            let n = s.now.get(i).copied();
            let name = n.and_then(|n| act(n, k));
            r.root.SetIsVisible(name.is_some())?;
            if let Some(name) = name {
                r.say(Words::Name(name.into()));
                r.dress(ui, ink, n == Some(Now::Call) && k.mic == Some(true))?;
            }
        }
        let (alone, (cover, icon)) = (s.now.len() == 1, s.pictured);
        s.cover.SetIsVisible(cover && song.is_some())?;
        s.icon.SetIsVisible(icon && alone && song.is_some())?;
        let now = &s.now;
        s.sheet.body.redraw(ui, (WIDE, s.high), |c| {
            let (full, soft, pale) = (c.color(ink, 0.95)?, c.color(ink, SECOND)?, c.color(ink, 0.10)?);
            let empty = |x: f32, y: f32, side: f32| {
                c.card((x, y, side, side), 10.0, &pale);
                ui.text.sign(c.dc, '\u{ec4f}', side * 0.38, (x, y, side, side), &soft)
            };
            if let (true, Some(song)) = (alone, song) {
                let wide = WIDE - PAD * 2.0 - COVER - 14.0;
                let left = if icon { PAD + 24.0 } else { PAD };
                ui.text.draw(c.dc, &song.name, SMALL, (left, 13.0, wide - left + PAD, 18.0), &soft)?;
                ui.text.draw(c.dc, &song.title, WHAT, (PAD, 36.0, wide, 21.0), &full)?;
                ui.text.draw(c.dc, &song.artist, SMALL, (PAD, 56.0, wide, 18.0), &soft)?;
                return if cover { Ok(()) } else { empty(WIDE - PAD - COVER, PAD, COVER) };
            }
            for (i, n) in now.iter().enumerate() {
                let y = row(i);
                if i > 0 {
                    c.card((TEXT_AT, y, WIDE - PAD - TEXT_AT, 1.0 / ui.scale * ui.scale.floor().max(1.0)), 0.0, &c.color(ink, 0.12)?);
                }
                let mid = y + (ROW - SMALLER) / 2.0;
                let (title, state, end) = if let (Now::Song, Some(song)) = (n, song) {
                    if !cover {
                        empty(PAD, mid, SMALLER)?;
                    }
                    (song.title.clone(), song.artist.clone(), WIDE - PAD - 17.0 - 76.0 - 17.0)
                } else {
                    let Some((sign, title, state)) = says(*n, k) else { continue };
                    c.disc((PAD + SMALLER / 2.0, y + ROW / 2.0), SMALLER / 2.0, &pale);
                    ui.text.sign(c.dc, sign, 18.0, (PAD, mid, SMALLER, SMALLER), &full)?;
                    (title, state, if act(*n, k).is_some() { WIDE - PAD - ACT.0 } else { WIDE - PAD })
                };
                let wide = end - TEXT_AT - 8.0;
                ui.text.draw(c.dc, &title, ROW_NAME, (TEXT_AT, y + 11.0, wide, 19.0), &full)?;
                ui.text.draw(c.dc, &state, SMALL, (TEXT_AT, y + 30.0, wide, 18.0), &soft)?;
            }
            Ok(())
        })
    }

    /// The picture of what plays, or of the app. None if there is none.
    pub fn picture(&mut self, ui: &Ui, cover: bool, pixels: Option<(&[u8], u32)>) -> Result<()> {
        let s = &mut self.song;
        let there = pixels.is_some();
        if let Some((pixels, side)) = pixels {
            let brush = ui.c.CreateSurfaceBrushWithSurface(&ui.gpu.image(pixels, side)?)?;
            brush.SetStretch(CompositionStretch::UniformToFill)?;
            if cover { &s.cover } else { &s.icon }.SetBrush(&brush)?;
        }
        if cover { s.pictured.0 = there } else { s.pictured.1 = there }
        let ink = self.ink();
        self.draw_song(ui, ink)
    }

    /// What a row does, or the button on it.
    pub(super) fn now_does(&self, i: usize, act: bool) -> Option<Do> {
        Some(match (self.song.now.get(i)?, act) {
            (Now::Call, true) => Do::Turn("mic"),
            (Now::Call, false) => Do::Talk,
            (Now::Low, true) => Do::Open("ms-settings:batterysaver"),
            (Now::Low, false) => Do::Open("ms-settings:powersleep"),
            // Its list grows out of the slider, if there is one.
            (Now::Ears, _) if self.cells.iter().any(|c| c.piece == Piece::Sound) => Do::List(List::Sound),
            (Now::Ears, _) => Do::Open("ms-settings:sound"),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_takes_more_than_there_is_room_for() {
        for now in [vec![Now::Song], vec![Now::Call], vec![Now::Call, Now::Song], vec![Now::Song, Now::Ears], vec![]] {
            assert!(high(&now) <= NOW, "{now:?}");
            assert!((0..now.len()).all(|i| row(i) + ROW <= NOW - EDGE + 0.01));
        }
    }

    #[test]
    fn headphones_say_as_much_as_they_know() {
        let state = |e| says(Now::Ears, &Known { ears: Some(e), ..Default::default() }).unwrap().2;
        assert_eq!(state(Ears { left: Some(80), right: Some(75), whole: Some(70), ..Default::default() }), "Left 80%  Right 75%");
        assert_eq!(state(Ears { whole: Some(70), ..Default::default() }), "Battery 70%");
        assert_eq!(state(Ears::default()), "Connected");
        assert_eq!((clock(65), clock(3725)), ("1:05".into(), "1:02:05".into()));
    }
}
