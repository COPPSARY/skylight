//! Now playing: artwork and waveform when compact, full controls when open.

use super::lyrics::Sheet;
use super::touch::{pop, slide, Bead, Skip, Toggle};
use super::parts::{icon, tinted, Bars, Cover, Slider, BARS};
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::tr;
use crate::launch;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::levels::BANDS;
use crate::sources::lyrics::{current, Line};
use crate::sources::apps::{belongs, Faces};
use crate::sources::media::{Art, Command, Player, Track};
use crate::sources::mixer::{self, Sound};
use crate::sources::volume::{Output, Volume};
use crate::ui::{Canvas, Layer, Ui};
use crate::window::tallest;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::UI::Composition::{ContainerVisual, Visual};

const PAD: f32 = 22.0;
const COVER: f32 = 60.0;
/// Title and artist.
const HEADER_X: f32 = PAD + COVER + 14.0;
const HEADER_Y: f32 = 26.0;
/// Time a player gets to follow a press.
const ANSWER: Duration = Duration::from_millis(1500);
const TIME_Y: f32 = 104.0;
const SEEK_X: f32 = PAD + 48.0;
const CONTROLS_Y: f32 = 144.0;
/// From play to the buttons beside it.
const STEP: f32 = 86.0;
const VOLUME_Y: f32 = 184.0;
const LOUD_X: f32 = PAD + 34.0;
/// Player icons and the button for the sound list.
const STRIP_Y: f32 = 222.0;
const STRIP_H: f32 = 40.0;
/// Room for the words beside the button for the sound list.
const MIX_W: f32 = 80.0;
const FACE: f32 = 26.0;
const FACE_STEP: f32 = 38.0;
const MAX_FACES: usize = 7;
/// Height of the button for the tall lyrics view, beside the waveform.
const QUOTE_Y: f32 = 50.0;
/// The tall view: where the lines start, and the time and buttons below them.
const SHEET_Y: f32 = 88.0;
const FOOT: f32 = 104.0;
/// It is no taller than this, so the screen under it stays in sight.
const TOWER: f32 = 480.0;
/// Where the lines start and end beside the player, on a card with two sides.
const ASIDE_Y: f32 = 14.0;
const ASIDE_FOOT: f32 = 16.0;
/// A second click right after opening must not pick a line.
const SETTLE: Duration = Duration::from_millis(500);
/// How long the tall view waits for the lyrics of a new song.
const PATIENCE: Duration = Duration::from_secs(6);
const LYRICS_Y: f32 = 244.0;
const LYRICS_H: f32 = 56.0;
const ROW: f32 = 38.0;
const LIST_Y: f32 = 94.0;
const MAX_ROWS: usize = 5;
const SOUND_ROW: f32 = 46.0;

// What follows depends on `w`, the width of the open card.

fn header_size(w: f32) -> (f32, f32) {
    (w - HEADER_X - PAD - 34.0, 48.0)
}

fn seek_size(w: f32) -> (f32, f32) {
    (w - PAD * 2.0 - 96.0, 6.0)
}

fn loud_size(w: f32) -> (f32, f32) {
    (w - PAD * 2.0 - 76.0, 6.0)
}

/// Where the button for the outputs is, and the one for the sound list.
fn output_x(w: f32) -> f32 {
    w - PAD - 11.0
}

fn quote_x(w: f32) -> f32 {
    w - PAD - BARS.0 - 28.0
}

/// How many player icons fit beside the button for the sound list.
fn face_room(w: f32) -> usize {
    (((output_x(w) - 28.0 - MIX_W - PAD) / FACE_STEP) as usize).min(MAX_FACES)
}

// Sound list columns. The volume gets shorter in a narrow card, to leave the
// names room.

fn level_size(w: f32) -> (f32, f32) {
    ((w - 240.0).clamp(60.0, 130.0), 6.0)
}

fn star_x(w: f32) -> f32 {
    w - PAD - 9.0
}

fn play_x(w: f32) -> f32 {
    star_x(w) - 28.0
}

fn level_x(w: f32) -> f32 {
    play_x(w) - 24.0 - level_size(w).0
}

/// Song line in the wide bar: where it starts and how long it may get.
const LINE_X: f32 = 38.0;
const LINE_W: f32 = 160.0;

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Seek,
    Volume,
    /// A row of the sound list.
    App(usize),
}

/// What the open view shows below the song.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Controls,
    Outputs,
    Sounds,
    Lyrics,
}

/// A line in the sound list: a player, an app making sound, or both.
struct Row {
    name: String,
    icon: Option<Arc<Art>>,
    /// Index into the players.
    player: Option<usize>,
    /// Index into the sounds.
    sound: Option<usize>,
}

/// Players first, then everything else that is making sound.
fn rows(players: &[Player], sounds: &[Sound], faces: &mut Faces) -> Vec<Row> {
    let mut all: Vec<Row> = players
        .iter()
        .enumerate()
        .map(|(i, p)| Row {
            name: p.name.clone(),
            icon: p.icon.clone(),
            player: Some(i),
            sound: sounds.iter().position(|s| belongs(&p.id, &s.stem)),
        })
        .collect();
    for (i, s) in sounds.iter().enumerate() {
        if s.active && !all.iter().any(|r| r.sound == Some(i)) {
            let face = faces.get(&s.path, Some(&s.path));
            all.push(Row { name: face.name, icon: face.icon, player: None, sound: Some(i) });
        }
    }
    all.truncate(MAX_ROWS);
    all
}

pub struct Music {
    track: Track,
    send: Sender<Command>,
    volume: Option<Volume>,
    form: Form,
    lines: Vec<Line>,
    line: Option<usize>,
    page: Page,
    outputs: Vec<Output>,
    players: Vec<Player>,
    sounds: Vec<Sound>,
    rows: Vec<Row>,
    faces: Faces,
    grab: Option<(Grab, f32)>,
    cover: Cover,
    bars: Bars,
    header: Layer,
    /// Title and artist in the wide bar, and the width they need.
    strap: Layer,
    line_w: f32,
    /// Paused for a while: only the artwork stays in the bar.
    resting: bool,
    time: Layer,
    seek: Slider,
    controls: ContainerVisual,
    back: Skip,
    toggle: Toggle,
    next: Skip,
    bead: Bead,
    /// The button already shows what a press will do; the player answers later.
    guess: Option<Instant>,
    /// Direction of the last skip.
    way: f32,
    loud: Slider,
    loud_icons: Layer,
    lyrics: Layer,
    quote: Layer,
    sheet: Sheet,
    /// Light circles behind the buttons on the artwork.
    /// Height of the tall view.
    tall: f32,
    turned: Instant,
    /// A new song started in the tall view and its lyrics are on their way.
    waiting: Option<Instant>,
    list: Layer,
    strip: Layer,
    levels: Vec<Slider>,
    bubble: Layer,
    /// Where the open view is.
    col: Column,
    /// The other side of a card with two, where the full lyrics go.
    beside: Option<Column>,
    /// The words beside the player were closed, so they stay away until the
    /// card is opened again.
    shut: bool,
    /// Where the lines were last put, and their width.
    placed: Option<((f32, f32), f32)>,
}

/// What the row of players shows of them.
fn faces(players: &[Player]) -> Vec<(Option<*const Art>, bool)> {
    players.iter().map(|p| (p.icon.as_ref().map(Arc::as_ptr), p.shown)).collect()
}

impl Music {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape, track: Track, send: Sender<Command>) -> Result<Self> {
        let mut me = Self {
            cover: Cover::new(ui)?,
            bars: Bars::new(ui)?,
            header: ui.layer(header_size(W), |_| Ok(()))?,
            strap: ui.layer((LINE_W, PILL), |_| Ok(()))?,
            line_w: 0.0,
            resting: false,
            time: ui.layer((W - PAD * 2.0, 18.0), |_| Ok(()))?,
            seek: Slider::new(ui, seek_size(W))?,
            controls: ui.c.CreateContainerVisual()?,
            back: Skip::new(ui, -1.0)?,
            toggle: Toggle::new(ui, track.playing)?,
            next: Skip::new(ui, 1.0)?,
            bead: Bead::new(ui, &main.content)?,
            guess: None,
            way: 1.0,
            loud: Slider::new(ui, loud_size(W))?,
            loud_icons: ui.layer((W, 30.0), |_| Ok(()))?,
            lyrics: ui.layer((W - PAD * 2.0, LYRICS_H), |_| Ok(()))?,
            quote: ui.layer((34.0, 34.0), |_| Ok(()))?,
            sheet: Sheet::new(ui, &main.content.Children()?, (left(W) + PAD, SHEET_Y), W - PAD * 2.0)?,
            tall: 0.0,
            turned: Instant::now(),
            waiting: None,
            list: ui.layer((W, SOUND_ROW * MAX_ROWS as f32), |_| Ok(()))?,
            strip: ui.layer((W, STRIP_H), |_| Ok(()))?,
            levels: (0..MAX_ROWS).map(|_| Slider::new(ui, level_size(W))).collect::<Result<_>>()?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            track, send,
            volume: Volume::new().ok(),
            form: Form::Hidden,
            lines: vec![],
            line: None,
            page: Page::Controls,
            outputs: vec![],
            players: vec![],
            sounds: vec![],
            rows: vec![],
            faces: Faces::new((FACE * ui.scale) as u32),
            grab: None,
            col: Column::card(),
            beside: None,
            shut: false,
            placed: None,
        };
        let put = main.content.Children()?;
        for layer in [&me.header, &me.time, &me.loud_icons, &me.lyrics, &me.quote, &me.list, &me.strip] {
            put.InsertAtTop(&layer.visual)?;
        }
        for root in [&me.back.root, &me.toggle.root, &me.next.root] {
            me.controls.Children()?.InsertAtTop(root)?;
        }
        me.controls.SetOpacity(0.0)?;
        put.InsertAtTop(&me.controls)?;
        for slider in [&me.seek, &me.loud].into_iter().chain(&me.levels) {
            slider.root.SetOpacity(0.0)?;
            put.InsertAtTop(&slider.root)?;
        }
        put.InsertAtTop(&me.strap.visual)?;
        put.InsertAtTop(&me.cover.visual)?;
        put.InsertAtTop(&me.bars.root)?;
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        me.lay(ui)?;
        me.draw_song(ui)?;
        Ok(me)
    }

    /// Puts all that has a set place in the open view into its column. It glides
    /// there if the view is open already.
    fn lay(&mut self, ui: &Ui) -> Result<()> {
        let open = self.form == Form::Expanded;
        let put = |v: Visual, x: f32, y: f32| {
            let to = ui.v3((x, y));
            if open { ui.spring_v3(&v, "Offset", to) } else { ui.put(&v, to) }
        };
        let Column { from: x, width: w } = self.col;
        self.header.resize(ui, header_size(w))?;
        self.time.resize(ui, (w - PAD * 2.0, 18.0))?;
        self.loud_icons.resize(ui, (w, 30.0))?;
        self.lyrics.resize(ui, (w - PAD * 2.0, LYRICS_H))?;
        self.list.resize(ui, (w, SOUND_ROW * MAX_ROWS as f32))?;
        self.strip.resize(ui, (w, STRIP_H))?;
        self.seek.resize(ui, seek_size(w).0)?;
        self.loud.resize(ui, loud_size(w).0)?;
        for level in &mut self.levels {
            level.resize(ui, level_size(w).0)?;
        }
        let (at, wide) = match self.beside {
            Some(b) => ((b.from + PAD, ASIDE_Y), b.width - PAD * 2.0),
            None => ((x + PAD, SHEET_Y), w - PAD * 2.0),
        };
        // Placing them drops the lines, which may still be fading out.
        if self.placed != Some((at, wide)) {
            self.placed = Some((at, wide));
            self.sheet.place(ui, at, wide)?;
        }
        for (layer, at) in [
            (&self.header, (HEADER_X, HEADER_Y)),
            (&self.time, (PAD, TIME_Y - 9.0)),
            (&self.loud_icons, (0.0, VOLUME_Y - 15.0)),
            (&self.lyrics, (PAD, LYRICS_Y)),
            (&self.quote, (quote_x(w) - 17.0, QUOTE_Y - 17.0)),
            (&self.list, (0.0, LIST_Y)),
            (&self.strip, (0.0, STRIP_Y - STRIP_H / 2.0)),
        ] {
            put(layer.visual.cast()?, x + at.0, at.1)?;
        }
        for (root, middle, side) in [
            (&self.back.root, w / 2.0 - STEP, 32.0),
            (&self.toggle.root, w / 2.0, 48.0),
            (&self.next.root, w / 2.0 + STEP, 32.0),
        ] {
            put(root.cast()?, x + middle - side / 2.0, CONTROLS_Y - side / 2.0)?;
        }
        put(self.seek.root.cast()?, x + SEEK_X, TIME_Y - 3.0)?;
        put(self.loud.root.cast()?, x + LOUD_X, VOLUME_Y - 3.0)?;
        for (i, level) in self.levels.iter().enumerate() {
            let y = LIST_Y + (i as f32 + 0.5) * SOUND_ROW - level_size(w).1 / 2.0;
            put(level.root.cast()?, x + level_x(w), y)?;
        }
        self.draw_loud_icons(ui)
    }

    fn draw_loud_icons(&self, ui: &Ui) -> Result<()> {
        let w = self.col.width;
        self.loud_icons.redraw(ui, |c| {
            icon(c, &icons::SPEAKER, (PAD + 11.0, 15.0), 22.0, 0.65)?;
            icon(c, &icons::HEADPHONES, (output_x(w), 15.0), 24.0, 0.85)
        })
    }

    /// Whether the full lyrics are open.
    pub fn sings(&self) -> bool {
        self.page == Page::Lyrics
    }

    /// Words beside the player, which then stays as it is.
    fn aside(&self) -> bool {
        self.sings() && self.beside.is_some()
    }

    /// Words over the player, which makes a tall view of it.
    fn towers(&self) -> bool {
        self.sings() && self.beside.is_none()
    }

    /// Opens the words with the card, for when they go beside the player.
    pub fn lead(&mut self, ui: &Ui) -> Result<()> {
        if self.page == Page::Controls && !self.shut && self.has_lyrics() {
            self.unroll(ui)?;
            self.turned = Instant::now();
            self.page = Page::Lyrics;
        }
        Ok(())
    }

    pub fn set_beside(&mut self, ui: &Ui, beside: Option<Column>) -> Result<()> {
        if self.beside == beside {
            return Ok(());
        }
        self.beside = beside;
        self.lay(ui)?;
        if self.sings() { self.unroll(ui) } else { Ok(()) }
    }

    pub fn track(&self) -> &Track {
        &self.track
    }

    pub fn update(&mut self, ui: &Ui, track: Track) -> Result<()> {
        let art = |t: &Track| t.art.as_ref().map(std::sync::Arc::as_ptr);
        let new_song = !self.track.same_song(&track);
        let redraw = new_song || art(&self.track) != art(&track);
        let toggled = self.track.playing != track.playing;
        self.track = track;
        if new_song {
            self.lines.clear();
            self.line = None;
            self.draw_lyrics(ui)?;
            if self.page == Page::Lyrics {
                self.waiting = Some(Instant::now());
                self.sheet.show(ui, false)?;
            } else {
                self.quote.show(ui, false)?;
            }
        }
        if redraw {
            self.draw_song(ui)?;
            if new_song && self.form == Form::Expanded {
                self.header.pulse(ui)?;
                slide(ui, &self.header.visual.cast()?, (self.col.from + HEADER_X, HEADER_Y), self.way)?;
                self.cover.visual.SetCenterPoint(ui.v3((COVER / 2.0, COVER / 2.0)))?;
                pop(ui, &self.cover.visual.cast()?, 0.84)?;
                self.way = 1.0;
            }
        }
        if toggled {
            self.place_cover(ui)?;
        }
        self.settle(ui)?;
        if !self.track.playing {
            self.bars.set(ui, &[0.0; BANDS])?;
        }
        self.run_seek(ui)?;
        self.tick(ui)
    }

    pub fn set_players(&mut self, ui: &Ui, players: Vec<Player>) -> Result<()> {
        // Players report every few seconds, mostly without news.
        let same = faces(&self.players) == faces(&players);
        self.players = players;
        if !same {
            self.draw_strip(ui)?;
        }
        if self.page == Page::Sounds { self.refresh_sounds(ui) } else { Ok(()) }
    }

    fn refresh_sounds(&mut self, ui: &Ui) -> Result<()> {
        if matches!(self.grab, Some((Grab::App(_), _))) {
            return Ok(());
        }
        self.sounds = mixer::sounds();
        self.rows = rows(&self.players, &self.sounds, &mut self.faces);
        self.draw_sounds(ui)?;
        self.show_levels(ui)
    }

    fn show_levels(&self, ui: &Ui) -> Result<()> {
        let open = self.form == Form::Expanded && self.page == Page::Sounds;
        for (i, slider) in self.levels.iter().enumerate() {
            let sound = self.rows.get(i).and_then(|r| self.sounds.get(r.sound?)).filter(|_| open);
            if let Some(sound) = sound {
                slider.set(ui, sound.volume)?;
            }
            let (to, time) = if sound.is_some() { (1.0, 280) } else { (0.0, 140) };
            ui.ease(&slider.root, "Opacity", to, time)?;
        }
        Ok(())
    }

    pub fn levels(&self, ui: &Ui, levels: &[f32; BANDS]) -> Result<()> {
        if self.track.playing && self.form != Form::Hidden { self.bars.set(ui, levels) } else { Ok(()) }
    }

    /// True while the waveform is on screen and has something to show.
    pub fn wants_levels(&self) -> bool {
        self.track.playing && self.form != Form::Hidden
    }

    pub fn set_lyrics(&mut self, ui: &Ui, lines: Vec<Line>) -> Result<()> {
        self.waiting = None;
        if self.lines == lines && self.page != Page::Lyrics {
            return Ok(());
        }
        self.lines = lines;
        self.line = None;
        self.draw_lyrics(ui)?;
        self.draw_header(ui)?;
        if self.page == Page::Lyrics {
            if self.has_lyrics() {
                self.unroll(ui)?;
            } else {
                self.page = Page::Controls;
            }
        }
        self.sync_lyrics(ui)?;
        self.arrange(ui, self.form)
    }

    pub fn volume_changed(&self, ui: &Ui) -> Result<()> {
        match &self.volume {
            Some(v) if !matches!(self.grab, Some((Grab::Volume, _))) => self.loud.set(ui, v.get()),
            _ => Ok(()),
        }
    }

    /// Redraws the clock and returns when to call again, if it is running.
    pub fn tick(&mut self, ui: &Ui) -> Result<()> {
        self.settle(ui)?;
        if self.waiting.is_some_and(|w| w.elapsed() > PATIENCE) {
            return self.set_lyrics(ui, vec![]);
        }
        if self.form == Form::Expanded && self.page == Page::Sounds {
            return self.refresh_sounds(ui);
        }
        if self.form != Form::Expanded || !self.playable() {
            return Ok(());
        }
        let now = match self.grab {
            Some((Grab::Seek, part)) => part as f64 * self.track.length,
            _ => self.track.position(),
        };
        let length = self.track.length;
        self.time.redraw(ui, |c| {
            let small = |align| style(12.0, 550.0, align);
            let (w, dim) = (self.col.width - PAD * 2.0, c.white(0.55)?);
            c.text.draw(c.dc, &clock(now), small(Align::Left), (0.0, 0.0, 46.0, 18.0), &dim)?;
            if length > 0.0 {
                let rest = format!("-{}", clock(length - now));
                c.text.draw(c.dc, &rest, small(Align::Right), (w - 46.0, 0.0, 46.0, 18.0), &dim)?;
            }
            Ok(())
        })?;
        self.sync_lyrics(ui)
    }

    /// Time until the clock or the lyric line changes next.
    pub fn next_tick(&self) -> Option<Duration> {
        if self.form == Form::Expanded && self.page == Page::Sounds {
            return Some(Duration::from_secs(1));
        }
        if self.waiting.is_some() {
            return Some(Duration::from_secs(1));
        }
        if self.form != Form::Expanded || !self.track.playing || !self.playable() {
            return None;
        }
        let now = self.track.position();
        let second = 1.0 - now.fract();
        let line = self.lines.iter().map(|l| l.at - now).find(|d| *d > 0.0).unwrap_or(second);
        Some(Duration::from_secs_f64(second.min(line).max(0.02) + 0.005))
    }

    /// The page has the clock and the play buttons.
    fn playable(&self) -> bool {
        matches!(self.page, Page::Controls | Page::Lyrics)
    }

    /// Lays the lines out for the tall view.
    fn unroll(&mut self, ui: &Ui) -> Result<()> {
        let need = self.sheet.fill(ui, &self.lines)? + SHEET_Y + FOOT;
        self.tall = need.clamp(LYRICS_Y + LYRICS_H, TOWER.min(tallest(ui.scale)));
        self.line = current(&self.lines, self.track.position() + 0.15);
        self.sheet.tint(crate::theme::accent(self.track.art.as_ref().map_or((1.0, 1.0, 1.0), |a| a.accent)));
        let high = match self.beside {
            Some(_) => LYRICS_Y + LYRICS_H + 8.0 - ASIDE_Y - ASIDE_FOOT,
            None => self.tall - SHEET_Y - FOOT,
        };
        self.sheet.open(ui, high, self.line)
    }

    /// Opens or closes the tall view.
    fn sing(&mut self, ui: &Ui) -> Result<()> {
        pop(ui, &self.quote.visual.cast()?, 0.8)?;
        self.shut = self.page == Page::Lyrics;
        if self.page == Page::Lyrics {
            self.waiting = None;
            return self.turn(ui, Page::Controls);
        }
        self.unroll(ui)?;
        self.turned = Instant::now();
        self.turn(ui, Page::Lyrics)
    }

    /// Frees what only the full lyrics need.
    pub fn trim(&mut self) -> Result<()> {
        if self.page != Page::Lyrics {
            self.sheet.clear()?;
        }
        Ok(())
    }

    /// How far the clock and the play buttons sit below their usual place.
    fn low(&self) -> f32 {
        if self.towers() { self.tall - 186.0 } else { 0.0 }
    }

    fn has_lyrics(&self) -> bool {
        !self.lines.is_empty()
    }

    fn sync_lyrics(&mut self, ui: &Ui) -> Result<()> {
        // Slightly early, because the change itself takes a moment.
        let line = current(&self.lines, self.track.position() + 0.15);
        if line != self.line {
            self.line = line;
            self.draw_lyrics(ui)?;
            if self.form == Form::Expanded && self.page == Page::Controls {
                self.lyrics.pulse(ui)?;
            }
        }
        if self.page == Page::Lyrics && self.waiting.is_none() {
            self.sheet.follow(ui, line)?;
        }
        Ok(())
    }

    fn draw_lyrics(&self, ui: &Ui) -> Result<()> {
        let text = |i: usize| self.lines.get(i).map_or("", |l| l.text.as_str());
        let at = self.line.map_or(0, |i| i + 1);
        let now = self.line.map_or("\u{2022} \u{2022} \u{2022}", text);
        let accent = crate::theme::accent(self.track.art.as_ref().map_or((1.0, 1.0, 1.0), |a| a.accent));
        self.lyrics.redraw(ui, |c| {
            if !self.lines.is_empty() {
                let w = self.col.width - PAD * 2.0;
                let line = |size, weight| style(size, weight, Align::Center);
                let (big, small) = (line(16.0, 680.0), line(14.0, 560.0));
                c.text.draw(c.dc, now, c.text.fit(now, big, w)?, (0.0, 2.0, w, 24.0), &c.color(accent, 1.0)?)?;
                c.text.draw(c.dc, text(at), c.text.fit(text(at), small, w)?, (0.0, 27.0, w, 22.0), &c.white(0.38)?)?;
            }
            Ok(())
        })
    }

    pub fn rest(&mut self, resting: bool) {
        self.resting = resting;
    }

    fn draw_header(&self, ui: &Ui) -> Result<()> {
        let button = if self.has_lyrics() || self.page == Page::Lyrics { 38.0 } else { 0.0 };
        let w = header_size(self.col.width).0 - button;
        self.header.redraw(ui, |c| {
            let t = &self.track;
            c.text.draw(c.dc, &t.title, style(17.0, 620.0, Align::Left), (0.0, 0.0, w, 25.0), &c.white(1.0)?)?;
            c.text.draw(c.dc, &t.artist, style(15.0, 450.0, Align::Left), (0.0, 25.0, w, 22.0), &c.white(0.6)?)
        })
    }

    fn draw_quote(&self, ui: &Ui) -> Result<()> {
        let on = self.page == Page::Lyrics;
        self.quote.redraw(ui, |c| {
            c.disc((17.0, 17.0), 16.0, &c.white(if on { 0.92 } else { 0.13 })?);
            let ink = if on { crate::theme::inverse() } else { crate::theme::ink() };
            tinted(c, &icons::QUOTE, (17.0, 17.5), 19.0, ink, 0.95)
        })
    }

    fn draw_song(&mut self, ui: &Ui) -> Result<()> {
        let art = self.track.art.clone();
        let art = art.as_deref();
        self.cover.paint(ui, art)?;
        self.bars.tint(ui, crate::theme::accent(art.map_or((1.0, 1.0, 1.0), |a| a.accent)))?;
        self.draw_header(ui)?;
        let (title, artist) = (style(13.5, 620.0, Align::Left), style(13.5, 450.0, Align::Left));
        let by = if self.track.artist.is_empty() { String::new() } else { format!("\u{b7} {}", self.track.artist) };
        let title_w = ui.text.width(&self.track.title, title)?.ceil().min(LINE_W) + 0.5;
        // Leave a stub of the artist out rather than show two letters of it.
        let left = LINE_W - title_w - 4.0;
        let by_w = if by.is_empty() || left < 40.0 { 0.0 } else { (ui.text.width(&by, artist)?.ceil() + 0.5).min(left) };
        self.strap.redraw(ui, |c| {
            c.text.draw(c.dc, &self.track.title, title, (0.0, 0.0, title_w, PILL), &c.white(1.0)?)?;
            c.text.draw(c.dc, &by, artist, (title_w + 4.0, 0.0, by_w, PILL), &c.white(0.55)?)
        })?;
        self.line_w = title_w + if by_w > 0.0 { by_w + 4.0 } else { 0.0 };
        self.bubble.redraw(ui, |c| match art {
            Some(art) => ui.gpu.circle(c.dc, &art.pixels, art.side, (PILL / 2.0, PILL / 2.0), 12.0),
            None => icon(c, &icons::NOTE, (PILL / 2.0, PILL / 2.0), 20.0, 0.9),
        })
    }

    /// Shows what the player really does, once it had time to follow a press.
    fn settle(&mut self, ui: &Ui) -> Result<()> {
        if self.guess.is_some_and(|g| self.track.playing != self.toggle.playing && g.elapsed() < ANSWER) {
            return Ok(());
        }
        self.guess = None;
        self.toggle.set(ui, self.track.playing)
    }

    /// Answers a press at once with a bead of glass.
    fn touch(&self, ui: &Ui, x: f32, y: f32, radius: f32) -> Result<()> {
        self.bead.press(ui, (self.col.from + x, y + self.low()), radius)
    }

    fn draw_list(&self, ui: &Ui) -> Result<()> {
        let w = self.col.width;
        self.list.redraw(ui, |c| {
            for (i, o) in self.outputs.iter().enumerate() {
                let middle = (i as f32 + 0.5) * ROW;
                let alpha = if o.current { 1.0 } else { 0.7 };
                icon(c, &icons::SPEAKER, (PAD + 11.0, middle), 20.0, alpha)?;
                let area = (PAD + 32.0, middle - 12.0, w - PAD * 2.0 - 64.0, 24.0);
                c.text.draw(c.dc, &o.name, style(15.0, 550.0, Align::Left), area, &c.white(alpha)?)?;
                if o.current {
                    icon(c, &icons::CHECK, (w - PAD - 10.0, middle), 18.0, 1.0)?;
                }
            }
            Ok(())
        })
    }

    fn draw_strip(&self, ui: &Ui) -> Result<()> {
        self.strip.redraw(ui, |c| {
            let y = STRIP_H / 2.0;
            let room = face_room(self.col.width);
            for (i, p) in self.players.iter().take(room).enumerate() {
                let at = (PAD + FACE / 2.0 + i as f32 * FACE_STEP, y);
                face(ui, c, p.icon.as_deref(), at, if p.shown { 1.0 } else { 0.45 })?;
                if p.shown && self.players.len() > 1 {
                    c.disc((at.0, y + FACE / 2.0 + 4.5), 1.8, &c.white(0.9)?);
                }
            }
            let w = self.col.width;
            let mut end = w - PAD;
            if self.mixes() {
                icon(c, &icons::MIXER, (output_x(w), y), 24.0, 0.85)?;
                let area = (output_x(w) - 20.0 - MIX_W, y - 10.0, MIX_W, 20.0);
                c.text.draw(c.dc, tr("App volume"), style(12.5, 550.0, Align::Right), area, &c.white(0.55)?)?;
                end = area.0 - 8.0;
            }
            // Which app the song comes from, by name.
            if let Some(p) = self.players.iter().find(|p| p.shown) {
                let x = PAD + self.players.len().min(room) as f32 * FACE_STEP - (FACE_STEP - FACE) + 9.0;
                let area = (x, y - 10.0, (end - x).max(0.0), 20.0);
                c.text.draw(c.dc, &p.name, style(12.5, 550.0, Align::Left), area, &c.white(0.55)?)?;
            }
            Ok(())
        })
    }

    /// Whether there is a list of sounds worth opening. A Mac names one player
    /// and keeps the volume of each app to itself.
    fn mixes(&self) -> bool {
        !cfg!(target_os = "macos") || self.players.len() > 1
    }

    fn draw_sounds(&self, ui: &Ui) -> Result<()> {
        let w = self.col.width;
        let (level_x, play_x, star_x) = (level_x(w), play_x(w), star_x(w));
        self.list.redraw(ui, |c| {
            for (i, row) in self.rows.iter().enumerate() {
                let y = (i as f32 + 0.5) * SOUND_ROW;
                let player = row.player.and_then(|p| self.players.get(p));
                face(ui, c, row.icon.as_deref(), (PAD + FACE / 2.0, y), 1.0)?;
                let (x, w) = (PAD + FACE + 10.0, level_x - PAD - FACE - 22.0);
                let title = player.map_or("", |p| p.title.as_str());
                let top = if title.is_empty() { y - 10.0 } else { y - 18.0 };
                c.text.draw(c.dc, &row.name, style(14.0, 600.0, Align::Left), (x, top, w, 20.0), &c.white(1.0)?)?;
                c.text.draw(c.dc, title, style(12.0, 450.0, Align::Left), (x, y, w, 17.0), &c.white(0.55)?)?;
                if let Some(p) = player {
                    icon(c, if p.playing { &icons::PAUSE } else { &icons::PLAY }, (play_x, y), 22.0, 1.0)?;
                    let star = if p.favourite { &icons::STAR } else { &icons::STAR_LINE };
                    icon(c, star, (star_x, y), 20.0, if p.favourite { 1.0 } else { 0.45 })?;
                }
            }
            Ok(())
        })
    }

    fn turn(&mut self, ui: &Ui, page: Page) -> Result<()> {
        self.page = page;
        self.grab = None;
        match page {
            Page::Sounds => self.refresh_sounds(ui)?,
            Page::Outputs => self.draw_list(ui)?,
            Page::Controls | Page::Lyrics => {}
        }
        self.arrange(ui, Form::Expanded)
    }

    fn tap_sound(&mut self, ui: &Ui, x: f32, y: f32) -> Result<()> {
        let at = ((y - LIST_Y) / SOUND_ROW).floor();
        let Some(row) = (at >= 0.0).then(|| self.rows.get(at as usize)).flatten() else {
            return self.turn(ui, Page::Controls);
        };
        let player = row.player.and_then(|p| self.players.get(p));
        let w = self.col.width;
        let (level_x, play_x, star_x) = (level_x(w), play_x(w), star_x(w));
        if row.sound.is_some() && x >= level_x - 8.0 && x <= level_x + level_size(w).0 + 8.0 {
            self.grab = Some((Grab::App(at as usize), 0.0));
            self.levels[at as usize].hold(ui, true)?;
            return self.pointer(ui, Pointer::Move, x, y).map(|_| ());
        }
        if player.is_some() && x > play_x - 16.0 {
            let middle = if x > (play_x + star_x) / 2.0 { star_x } else { play_x };
            self.touch(ui, middle, LIST_Y + (at + 0.5) * SOUND_ROW, 17.0)?;
        }
        match player {
            Some(p) if x > (play_x + star_x) / 2.0 => self.command(Command::Favour(p.id.clone())),
            Some(p) if x > play_x - 16.0 => self.command(Command::ToggleIn(p.id.clone())),
            Some(p) if x < level_x => {
                self.command(Command::Show(p.id.clone()));
                return self.turn(ui, Page::Controls);
            }
            None if x < level_x => {
                if let Some(s) = row.sound.and_then(|s| self.sounds.get(s)) {
                    launch::focus(&s.path);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Plays from the line at `y` among the words.
    fn pick(&mut self, ui: &Ui, y: f32) -> Result<()> {
        let line = self.sheet.line_at(y).filter(|_| self.turned.elapsed() > SETTLE);
        if let Some(i) = line.filter(|_| self.track.seekable && self.waiting.is_none()) {
            self.sheet.press(ui, i)?;
            self.sheet.picked();
            let to = self.lines[i].at;
            self.track.moved_to(to);
            self.command(Command::Seek(to));
            self.run_seek(ui)?;
            self.tick(ui)?;
        }
        Ok(())
    }

    fn run_seek(&self, ui: &Ui) -> Result<()> {
        let t = &self.track;
        if t.length <= 0.0 {
            return self.seek.set(ui, 0.0);
        }
        let (now, part) = (t.position(), (t.position() / t.length) as f32);
        if t.playing && self.form == Form::Expanded {
            self.seek.run(ui, part, t.length - now)
        } else {
            self.seek.set(ui, part)
        }
    }

    fn place_cover(&self, ui: &Ui) -> Result<()> {
        let (w, _) = self.size(self.form);
        // The open view may be a column to one side.
        let x = if self.form == Form::Expanded { self.col.from } else { left(w) };
        match self.form {
            Form::Expanded => {
                // Paused artwork steps back a little.
                let side = if self.track.playing { COVER } else { COVER - 8.0 };
                let inset = (COVER - side) / 2.0;
                self.cover.arrange(ui, (x + PAD + inset, 20.0 + inset), side, 13.0)?;
                ui.spring_v3(&self.bars.root, "Offset", ui.v3((x + w - PAD - BARS.0, 50.0 - BARS.1 / 2.0)))
            }
            Form::Bar(x) => {
                let edge = (PILL - 24.0) / 2.0;
                self.cover.arrange(ui, (x + edge + 1.0, edge), 24.0, 6.5)?;
                ui.spring_v3(&self.strap.visual, "Offset", ui.v3((x + LINE_X, 0.0)))?;
                let right = if self.resting { x + edge } else { x + LINE_X + self.line_w + 10.0 };
                ui.spring_v3(&self.bars.root, "Offset", ui.v3((right, (PILL - BARS.1) / 2.0)))
            }
            _ => {
                let (x, w) = match self.form {
                    Form::Wings(from, to) => (from, to - from),
                    _ => (left(self.size(Form::Compact).0), self.size(Form::Compact).0),
                };
                let side = 24.0;
                let edge = (PILL - side) / 2.0;
                self.cover.arrange(ui, (x + edge + 1.0, edge), side, 6.5)?;
                let right = x + w - edge - 4.0 - BARS.0;
                ui.spring_v3(&self.bars.root, "Offset", ui.v3((right, (PILL - BARS.1) / 2.0)))
            }
        }
    }

    fn command(&self, command: Command) {
        let _ = self.send.send(command);
    }
}

impl Activity for Music {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw_song(ui)?;
        self.draw_quote(ui)?;
        self.draw_lyrics(ui)?;
        self.draw_strip(ui)?;
        self.draw_loud_icons(ui)?;
        match self.page {
            Page::Outputs => self.draw_list(ui)?,
            Page::Sounds => self.draw_sounds(ui)?,
            Page::Controls | Page::Lyrics => {}
        }
        self.sheet.tint(crate::theme::accent(self.track.art.as_ref().map_or((1.0, 1.0, 1.0), |a| a.accent)));
        self.sheet.repaint(ui)?;
        // The clock.
        self.tick(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        let w = self.col.width;
        match form {
            Form::Expanded if self.page == Page::Outputs => {
                (w, LIST_Y + ROW * self.outputs.len() as f32 + 14.0)
            }
            Form::Expanded if self.page == Page::Sounds => {
                (w, LIST_Y + SOUND_ROW * self.rows.len().max(1) as f32 + 12.0)
            }
            Form::Expanded if self.towers() => (w, self.tall),
            // As high as with a line under the player, also while waiting for some.
            Form::Expanded if self.aside() => (w, LYRICS_Y + LYRICS_H + 8.0),
            Form::Expanded => (w, LYRICS_Y + if self.has_lyrics() { LYRICS_H + 8.0 } else { 4.0 }),
            Form::Wings(from, to) => (to - from, PILL),
            Form::Bar(_) if self.resting => (PILL, PILL),
            Form::Bar(_) => (LINE_X + self.line_w + 10.0 + BARS.0 + 12.0, PILL),
            _ => (204.0, PILL),
        }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let opened = form == Form::Expanded && self.form != Form::Expanded;
        self.form = form;
        if form != Form::Expanded {
            self.page = Page::Controls;
            self.waiting = None;
            self.sounds.clear();
            self.grab = None;
            if let Some(v) = &mut self.volume {
                v.close();
            }
        } else if opened {
            if let Some(v) = &mut self.volume {
                v.open();
                self.loud.set(ui, v.get())?;
            }
        }
        let open = form == Form::Expanded;
        self.shut &= open;
        let (sung, tower) = (open && self.sings(), open && self.towers());
        // The player as usual, also with the words beside it.
        let normal = open && (self.page == Page::Controls || sung && !tower);
        self.header.show(ui, open)?;
        self.strap.show(ui, matches!(form, Form::Bar(_)) && !self.resting)?;
        self.draw_quote(ui)?;
        self.quote.show(ui, tower || (normal && (sung || self.has_lyrics())))?;
        self.sheet.show(ui, sung && self.waiting.is_none())?;
        // The clock and the buttons ride on the bottom edge.
        let (x, low) = (self.col.from, self.low());
        ui.spring_v3(&self.time.visual, "Offset", ui.v3((x + PAD, TIME_Y - 9.0 + low)))?;
        ui.spring_v3(&self.seek.root, "Offset", ui.v3((x + SEEK_X, TIME_Y - 3.0 + low)))?;
        ui.spring_v3(&self.controls, "Offset", ui.v3((0.0, low)))?;
        self.time.show(ui, normal || tower)?;
        for layer in [&self.loud_icons, &self.strip] {
            layer.show(ui, normal)?;
        }
        self.lyrics.show(ui, normal && !sung && self.has_lyrics())?;
        self.list.show(ui, open && !normal && !tower)?;
        self.show_levels(ui)?;
        let fade = |on: bool| if on { (1.0, 280) } else { (0.0, 140) };
        let (to, time) = fade(normal || tower);
        ui.ease(&self.controls, "Opacity", to, time)?;
        ui.ease(&self.seek.root, "Opacity", to, time)?;
        let (to, time) = fade(normal);
        ui.ease(&self.loud.root, "Opacity", to, time)?;
        let (to, time) = fade(form != Form::Hidden);
        ui.ease(&self.cover.visual, "Opacity", to, time)?;
        let (to, time) = fade(form != Form::Hidden && !(self.resting && matches!(form, Form::Bar(_))));
        ui.ease(&self.bars.root, "Opacity", to, time)?;
        self.place_cover(ui)?;
        self.run_seek(ui)?;
        self.tick(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        Some(&self.bead)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.col == col {
            return Ok(());
        }
        self.col = col;
        self.lay(ui)?;
        self.draw_header(ui)?;
        self.draw_lyrics(ui)?;
        self.draw_strip(ui)?;
        match self.page {
            Page::Outputs => self.draw_list(ui),
            Page::Sounds => self.draw_sounds(ui),
            // Beside the player, the lines have a place of their own.
            Page::Lyrics if self.sheet.is_empty() => self.unroll(ui),
            Page::Lyrics | Page::Controls => Ok(()),
        }
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        let part = |from: f32, width: f32| ((x - from) / width).clamp(0.0, 1.0);
        let w = self.col.width;
        let (seek, loud, output_x) = (seek_size(w), loud_size(w), output_x(w));
        if let Some((grab, _)) = self.grab {
            let at = match grab {
                Grab::Seek => part(SEEK_X, seek.0),
                Grab::Volume => part(LOUD_X, loud.0),
                Grab::App(_) => part(level_x(w), level_size(w).0),
            };
            if let Grab::App(row) = grab {
                self.levels[row].set(ui, at)?;
                let sound = self.rows.get(row).and_then(|r| r.sound);
                if let Some(s) = sound.and_then(|s| self.sounds.get_mut(s)) {
                    s.set(at);
                }
            } else if grab == Grab::Volume {
                self.loud.set(ui, at)?;
                if let Some(v) = &self.volume {
                    v.set(at);
                }
            } else {
                self.seek.set(ui, at)?;
            }
            self.grab = Some((grab, at));
            if what == Pointer::Up {
                self.grab = None;
                for slider in [&self.seek, &self.loud].into_iter().chain(&self.levels) {
                    slider.hold(ui, false)?;
                }
                if grab == Grab::Seek {
                    let to = at as f64 * self.track.length;
                    self.track.moved_to(to);
                    self.command(Command::Seek(to));
                    self.run_seek(ui)?;
                }
            }
            self.tick(ui)?;
            return Ok(true);
        }
        if what != Pointer::Down {
            return Ok(false);
        }
        if self.aside() && x >= w {
            self.pick(ui, y - ASIDE_Y)?;
            return Ok(true);
        }
        if self.page == Page::Sounds {
            self.tap_sound(ui, x, y)?;
            return Ok(true);
        }
        if self.page == Page::Outputs {
            let row = ((y - LIST_Y) / ROW).floor();
            if row >= 0.0 && (row as usize) < self.outputs.len() {
                let picked = self.outputs.swap_remove(row as usize);
                if let Some(v) = &mut self.volume {
                    let _ = v.choose(&picked);
                }
            }
            self.turn(ui, Page::Controls)?;
            self.volume_changed(ui)?;
            return Ok(true);
        }
        let quoted = self.page == Page::Lyrics || self.has_lyrics();
        if quoted && (x - quote_x(w)).abs() <= 18.0 && (y - QUOTE_Y).abs() <= 18.0 {
            self.sing(ui)?;
            return Ok(true);
        }
        let low = self.low();
        // The usual places from here on, wherever the buttons ride.
        let (lifted, y) = (y, y - low);
        let tower = self.towers();
        if tower && y < TIME_Y - 14.0 {
            if lifted < SHEET_Y {
                return Ok(false);
            }
            self.pick(ui, lifted - SHEET_Y)?;
            return Ok(true);
        }
        let near = |cx: f32, cy: f32, reach: f32| (x - cx).abs() <= reach && (y - cy).abs() <= reach;
        let on = |from: f32, width: f32, cy: f32| x >= from - 8.0 && x <= from + width + 8.0 && (y - cy).abs() <= 12.0;
        if near(w / 2.0, CONTROLS_Y, 24.0) {
            self.touch(ui, w / 2.0, CONTROLS_Y, 27.0)?;
            pop(ui, &self.toggle.root.cast()?, 0.8)?;
            let playing = !self.toggle.playing;
            self.toggle.set(ui, playing)?;
            self.guess = Some(Instant::now());
            self.command(Command::Toggle);
        } else if near(w / 2.0 - STEP, CONTROLS_Y, 24.0) {
            self.touch(ui, w / 2.0 - STEP, CONTROLS_Y, 24.0)?;
            self.back.play(ui)?;
            self.way = -1.0;
            self.command(Command::Previous);
        } else if near(w / 2.0 + STEP, CONTROLS_Y, 24.0) {
            self.touch(ui, w / 2.0 + STEP, CONTROLS_Y, 24.0)?;
            self.next.play(ui)?;
            self.way = 1.0;
            self.command(Command::Next);
        } else if tower && !on(SEEK_X, seek.0, TIME_Y) {
            // The rest of the usual view is not here.
        } else if near(output_x, VOLUME_Y, 18.0) {
            self.touch(ui, output_x, VOLUME_Y, 19.0)?;
            self.outputs = self.volume.as_ref().and_then(|v| v.outputs().ok()).unwrap_or_default();
            self.outputs.truncate(MAX_ROWS);
            self.turn(ui, Page::Outputs)?;
        } else if self.mixes() && (output_x - MIX_W - 20.0..=output_x + 18.0).contains(&x) && (y - STRIP_Y).abs() <= 18.0 {
            self.touch(ui, output_x, STRIP_Y, 19.0)?;
            self.turn(ui, Page::Sounds)?;
        } else if (y - STRIP_Y).abs() <= 18.0 {
            let at = ((x - PAD + (FACE_STEP - FACE) / 2.0) / FACE_STEP).floor();
            let player = (at >= 0.0).then(|| self.players.iter().take(face_room(w)).nth(at as usize)).flatten();
            let Some(player) = player else { return Ok(true) };
            self.touch(ui, PAD + FACE / 2.0 + at * FACE_STEP, STRIP_Y, 19.0)?;
            self.command(Command::Show(player.id.clone()));
        } else if y >= LYRICS_Y && self.has_lyrics() && self.page == Page::Controls {
            self.sing(ui)?;
        } else if on(SEEK_X, seek.0, TIME_Y) && self.track.seekable && self.track.length > 0.0 {
            self.grab = Some((Grab::Seek, 0.0));
            self.seek.hold(ui, true)?;
            return self.pointer(ui, Pointer::Move, x, lifted);
        } else if on(LOUD_X, loud.0, VOLUME_Y) {
            self.grab = Some((Grab::Volume, 0.0));
            self.loud.hold(ui, true)?;
            return self.pointer(ui, Pointer::Move, x, y);
        } else {
            // Only the song itself leads to its app, not a missed button.
            return Ok(y > TIME_Y - 16.0);
        }
        Ok(true)
    }

    /// Only the words scroll, so the island can still be closed on the player.
    fn scrolls_at(&self, x: f32, y: f32) -> bool {
        on_words((x, y), self.col.width, self.beside.is_some(), self.tall)
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        if self.page != Page::Lyrics || self.waiting.is_some() || self.sheet.is_empty() {
            return Ok(false);
        }
        self.sheet.browse(ui, by)
    }

    fn open(&self) {
        launch::focus(&self.track.app);
    }
}

/// Whether a place on the open card is on the full lyrics: right of a player
/// `w` wide, or between its two parts in a view `tall` high.
fn on_words((x, y): (f32, f32), w: f32, beside: bool, tall: f32) -> bool {
    if beside { x >= w } else { (SHEET_Y..tall - FOOT).contains(&y) }
}

/// App icon with rounded corners, dimmed towards the island's black.
fn face(ui: &Ui, c: &Canvas, art: Option<&Art>, at: (f32, f32), alpha: f32) -> Result<()> {
    let Some(art) = art else { return icon(c, &icons::NOTE, at, FACE - 4.0, alpha) };
    ui.gpu.rounded(c.dc, &art.pixels, art.side, at, FACE, 7.0)?;
    if alpha < 1.0 { c.disc(at, FACE * 0.75, &c.color((0.0, 0.0, 0.0), 1.0 - alpha)?) }
    Ok(())
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_are_drawn_again_only_for_what_can_be_seen() {
        let icon = || Some(Arc::new(Art { pixels: vec![0; 4], side: 1, accent: (0.0, 0.0, 0.0) }));
        let player = |icon, title: &str, shown| Player {
            id: "a".into(), name: "A".into(), icon, title: title.into(), playing: true, shown, favourite: false,
        };
        let one = icon();
        let now = [player(one.clone(), "Song", true)];
        assert!(faces(&now) == faces(&[player(one.clone(), "Next song", true)]));
        assert!(faces(&now) != faces(&[player(one.clone(), "Song", false)]));
        assert!(faces(&now) != faces(&[player(icon(), "Song", true)]));
        assert!(faces(&now) != faces(&[]));
    }

    #[test]
    fn only_the_words_scroll() {
        let half = super::super::SONG_WIDTH / 2.0;
        // Beside the player, at any height.
        assert!(on_words((half + 40.0, 20.0), half, true, 0.0));
        assert!(!on_words((half - 40.0, 200.0), half, true, 0.0));
        // Over it, neither the song above nor the buttons below them.
        assert!(on_words((200.0, TOWER / 2.0), W, false, TOWER));
        assert!(!on_words((200.0, HEADER_Y), W, false, TOWER));
        assert!(!on_words((200.0, TOWER - 40.0), W, false, TOWER));
    }

    #[test]
    fn a_narrow_player_shows_fewer_icons() {
        assert_eq!(face_room(W), MAX_FACES);
        for w in [310.0, super::super::SONG_WIDTH / 2.0, W] {
            let end = PAD + face_room(w) as f32 * FACE_STEP - (FACE_STEP - FACE);
            assert!(face_room(w) > 2 && end < output_x(w) - 20.0 - MIX_W, "{w}");
        }
    }

    #[test]
    fn clock_reads_naturally() {
        assert_eq!(clock(-3.0), "0:00");
        assert_eq!(clock(65.9), "1:05");
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
