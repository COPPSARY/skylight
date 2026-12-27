//! The pet on the closed bar. What it does in a mood is drawn once, as a strip
//! of film behind a window as wide as one drawing. The compositor moves the
//! film from drawing to drawing, so it costs this process nothing, and asleep
//! nothing moves. On a Mac the compositor is this process, which draws again
//! only when the drawing changes.

use super::nature::{asleep, awake, cheer, dance, glad, preview, sulk};
use super::play::{play, Step};
use super::PILL;
use crate::island::pet::{Act, Mood};
use crate::pets::{Animal, Drawing, Thing, COLUMNS, ROWS};
use crate::shape::Shape;
use crate::ui::{ms, Ui};
use std::time::Instant;
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

/// What the bar gets wider by, so that nothing on it is covered.
pub const ROOM: f32 = 50.0;
/// Free space at its right, for the round end of the bar.
const BESIDE: f32 = 8.0;
/// Side of one dot of the drawings, at most.
const DOT: f32 = 2.0;
/// Part of a turn of the film in which one drawing takes the place of another.
/// It is over long before the next frame of any screen.
const SNAP: f32 = 0.00001;

/// Where the middle of the pet is on a bar from one canvas x to another, and
/// which part of the bar is its own. Without room of its own the bar is empty,
/// so it is in the middle.
pub fn perch((from, to): (f32, f32), room: f32) -> (f32, (f32, f32)) {
    if room > 0.0 {
        return (to - BESIDE - DOT * COLUMNS as f32 / 2.0, (to - room, to));
    }
    let middle = (from + to) / 2.0;
    (middle, (middle - ROOM / 2.0, middle + ROOM / 2.0))
}

/// With less room to each side than this it does not run about.
const SOME: i32 = 12;

/// How many dots it can walk to each side on an empty bar of this width. On a
/// very wide one it stays near the middle.
pub fn reach(wide: f32) -> i32 {
    ((wide / 2.0 - BESIDE) / DOT - COLUMNS as f32 / 2.0).clamp(0.0, 20.0) as i32
}

/// Pixels of the screen for one dot. Never a part of one, which would blur it.
pub fn dot(scale: f32) -> f32 {
    (DOT * scale).floor().max(1.0)
}

/// All it does in a mood, from where it is. Apart from falling asleep it begins
/// again after that.
fn scene(animal: Animal, mood: Mood, from: i32, reach: i32) -> Vec<Step> {
    if let Mood::Play(act) = mood {
        return play(animal, act, from, reach);
    }
    let mut all = react(animal, mood);
    all.iter_mut().for_each(|step| step.1.at = from);
    all
}

/// What it does when something happens, or nothing yet.
fn react(animal: Animal, mood: Mood) -> Vec<Step> {
    match mood {
        Mood::Awake => awake(animal),
        Mood::Dance => dance(animal),
        Mood::Cheer => cheer(animal),
        Mood::Sulk => sulk(animal),
        Mood::Glad => glad(animal),
        Mood::Asleep => asleep(animal),
        Mood::Play(_) => vec![],
    }
}

/// The step that stands for a mood when nothing may move.
fn quiet(mood: Mood, steps: usize) -> usize {
    match mood {
        Mood::Awake | Mood::Play(_) => 0,
        // Upright, with a note, confetti, a tear or a heart.
        Mood::Dance => 2,
        Mood::Cheer => 11,
        Mood::Sulk => 8,
        Mood::Glad => 14,
        Mood::Asleep => steps - 1,
    }
}

/// The drawings of something, each once, which of them shows for how long, and
/// where it is meanwhile, in dots.
pub struct Film {
    /// Dots of one drawing.
    pub size: (usize, usize),
    drawings: Vec<Drawing>,
    steps: Vec<(i32, u32)>,
    across: Vec<(i32, u32)>,
    down: Vec<(i32, u32)>,
}

/// Values that each hold for a time, as key frames from 0 to 1.
fn keys(steps: &[(i32, u32)]) -> Vec<(f32, i32)> {
    let long = steps.iter().map(|s| s.1).sum::<u32>() as f32;
    let (mut keys, mut from) = (vec![], 0);
    for same in steps.chunk_by(|a, b| a.0 == b.0) {
        let start = if from == 0 { 0.0 } else { from as f32 / long + SNAP };
        from += same.iter().map(|s| s.1).sum::<u32>();
        keys.extend([(start, same[0].0), (from as f32 / long, same[0].0)]);
    }
    keys
}

impl Film {
    pub fn new(size: (usize, usize), all: impl IntoIterator<Item = (u32, Drawing, (i32, i32))>) -> Self {
        let mut film = Self { size, drawings: vec![], steps: vec![], across: vec![], down: vec![] };
        for (time, drawing, (x, y)) in all {
            let at = film.drawings.iter().position(|d| *d == drawing).unwrap_or_else(|| {
                film.drawings.push(drawing);
                film.drawings.len() - 1
            });
            film.steps.push((at as i32, time));
            film.across.push((x, time));
            film.down.push((y, time));
        }
        film
    }

    fn pet(animal: Animal, steps: &[Step]) -> Self {
        Self::new((COLUMNS, ROWS), steps.iter().map(|(time, pose, air)| (*time, animal.draw(pose, air), (pose.at, 0))))
    }

    /// What it is like, or only how it looks if nothing may move.
    pub fn preview(animal: Animal, moves: bool) -> Self {
        let steps = preview(animal);
        Self::pet(animal, if moves { &steps } else { &steps[..1] })
    }

    /// What it plays with, or none if there is nothing.
    fn thing(steps: &[Step]) -> Option<Self> {
        let mut at = steps.iter().find_map(|s| s.1.with)?.1;
        Some(Self::new((Thing::SIZE, Thing::SIZE), steps.iter().map(|(time, pose, _)| match pose.with {
            Some((thing, to)) => {
                at = to;
                (*time, thing.draw(), to)
            }
            None => (*time, Drawing::EMPTY, at),
        })))
    }

    /// All drawings side by side as one picture, with dots of this many pixels.
    pub fn strip(&self, dot: usize) -> (Vec<u8>, (u32, u32)) {
        let one = self.size.0 * dot;
        let (wide, high) = (one * self.drawings.len(), self.size.1 * dot);
        let mut pixels = vec![0; wide * high * 4];
        self.drawings.iter().enumerate().for_each(|(i, d)| d.copy(&mut pixels, wide, i * one, self.size, dot));
        (pixels, (wide as u32, high as u32))
    }

    fn time(&self) -> u32 {
        self.steps.iter().map(|s| s.1).sum()
    }
}

/// Shows a film: a window as large as one drawing, which itself moves about.
pub struct Reel {
    /// Pixels of the screen for one dot.
    dot: f32,
    window: ContainerVisual,
    film: Option<SpriteVisual>,
}

impl Reel {
    pub fn new(ui: &Ui, (wide, high): (usize, usize), dot: f32, on: &ContainerVisual) -> Result<Self> {
        let window = ui.c.CreateContainerVisual()?;
        window.SetSize(Vector2 { x: dot * wide as f32, y: dot * high as f32 })?;
        window.SetClip(&ui.c.CreateInsetClip()?)?;
        on.Children()?.InsertAtTop(&window)?;
        Ok(Self { dot, window, film: None })
    }

    /// Stands still, so many dots from its place.
    fn stay(&self, x: i32) -> Result<()> {
        for what in ["Offset.X", "Offset.Y"] {
            self.window.StopAnimation(&what.into())?;
        }
        self.window.SetOffset(Vector3 { x: x as f32 * self.dot, y: 0.0, z: 0.0 })?;
        self.film.as_ref().map_or(Ok(()), |film| film.StopAnimation(&"Offset.X".into()))
    }

    fn clear(&mut self) -> Result<()> {
        self.film.take().map_or(Ok(()), |old| self.window.Children()?.Remove(&old))
    }

    /// Puts in another film. Its last drawing stays, unless it goes on and on.
    pub fn load(&mut self, ui: &Ui, film: &Film, again: bool) -> Result<()> {
        let dot = self.dot;
        let (wide, high) = (dot * film.size.0 as f32, dot * film.size.1 as f32);
        let long = wide * film.drawings.len() as f32;
        let (pixels, size) = film.strip((dot * ui.gpu.fine()).round() as usize);
        let surface = ui.gpu.picture(&pixels, size)?;
        let (v, brush) = (ui.c.CreateSpriteVisual()?, ui.c.CreateSurfaceBrush()?);
        brush.SetSurface(&surface)?;
        v.SetSize(Vector2 { x: long, y: high })?;
        v.SetBrush(&brush)?;
        self.window.Children()?.InsertAtTop(&v)?;
        let end = |steps: &[(i32, u32)]| steps.last().map_or(0, |s| s.0) as f32;
        v.SetOffset(Vector3 { x: -wide * end(&film.steps), y: 0.0, z: 0.0 })?;
        self.window.SetOffset(Vector3 { x: dot * end(&film.across), y: dot * end(&film.down), z: 0.0 })?;
        let (strip, window) = (&v.cast::<Visual>()?, &self.window.cast::<Visual>()?);
        for (what, which, steps, by) in [
            (strip, "Offset.X", &film.steps, -wide), (window, "Offset.X", &film.across, dot), (window, "Offset.Y", &film.down, dot),
        ] {
            if steps.windows(2).all(|s| s[0].0 == s[1].0) {
                continue;
            }
            let (a, steady) = (ui.c.CreateScalarKeyFrameAnimation()?, ui.c.CreateLinearEasingFunction()?);
            for (at, value) in keys(steps) {
                a.InsertKeyFrameWithEasingFunction(at, by * value as f32, &steady)?;
            }
            a.SetDuration(ms(u64::from(film.time()) * 10))?;
            if again {
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            }
            what.StartAnimation(&which.into(), &a)?;
        }
        let old = self.film.replace(v);
        old.map_or(Ok(()), |old| self.window.Children()?.Remove(&old))
    }
}

pub struct Pet {
    animal: Animal,
    /// Its place on the bar.
    root: ContainerVisual,
    own: Reel,
    /// What it plays with.
    thing: Reel,
    /// Its mood and whether it moves, or none while it cannot be seen.
    now: Option<(Mood, bool)>,
    at: Option<Vector3>,
    /// How far it can walk to each side, in dots.
    reach: i32,
    /// Where it is on its way, and since when.
    path: Vec<(i32, u32)>,
    since: Instant,
}

impl Pet {
    pub fn new(ui: &Ui, main: &Shape, animal: Animal) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        let own = Reel::new(ui, (COLUMNS, ROWS), dot(ui.scale), &root)?;
        let thing = Reel::new(ui, (Thing::SIZE, Thing::SIZE), dot(ui.scale), &root)?;
        root.SetOpacity(0.0)?;
        main.lodge.Children()?.InsertAtTop(&root)?;
        Ok(Self { animal, root, own, thing, now: None, at: None, reach: 0, path: vec![], since: Instant::now() })
    }

    pub fn remove(&self, main: &Shape) -> Result<()> {
        main.lodge.Children()?.Remove(&self.root)
    }

    /// What it can do by itself where it is.
    pub fn acts(&self) -> &'static [Act] {
        let own = Act::of(self.animal);
        if self.reach < SOME { &own[..1] } else { own }
    }

    /// Puts the middle of it at this canvas x, from where it can walk `reach`
    /// dots to each side. `low` is how much lower than usual the bar's row is.
    pub fn place(&mut self, ui: &Ui, x: f32, low: f32, reach: i32) -> Result<()> {
        let dot = dot(ui.scale);
        if reach != self.reach {
            // The bar is another one now, so it comes back to its place.
            self.reach = reach;
            self.path.clear();
            self.now = self.now.map(|n| (n.0, !n.1));
            self.own.stay(0)?;
            self.thing.clear()?;
        }
        let left = (x * ui.scale - dot * COLUMNS as f32 / 2.0).round();
        let top = (low * ui.scale + (PILL * ui.scale - dot * ROWS as f32) / 2.0).round();
        let to = Vector3 { x: left, y: top, z: 0.0 };
        if self.at.replace(to) == Some(to) {
            return Ok(());
        }
        if self.now.is_some() {
            return ui.spring_v3(&self.root, "Offset", to);
        }
        self.root.StopAnimation(&"Offset".into())?;
        self.root.SetOffset(to)
    }

    /// Dots from its place to where it walked.
    fn walked(&self) -> i32 {
        let mut left = self.since.elapsed().as_millis() as u32 / 10;
        let now = self.path.iter().find(|(_, time)| {
            let here = left < *time;
            left = left.saturating_sub(*time);
            here
        });
        now.or(self.path.last()).map_or(0, |p| p.0)
    }

    /// The same, on the canvas.
    pub fn aside(&self, ui: &Ui) -> f32 {
        self.walked() as f32 * dot(ui.scale) / ui.scale
    }

    /// Shows a mood, or hides it. Hidden or without animations nothing moves.
    pub fn play(&mut self, ui: &Ui, mood: Option<Mood>) -> Result<()> {
        let now = mood.map(|m| (m, ui.motion));
        if now == self.now {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.now, now);
        // Whatever it was up to, it stops where it is.
        let from = self.walked();
        self.path = vec![(from, 1)];
        self.own.stay(from)?;
        self.thing.clear()?;
        let Some((mood, moves)) = now else {
            return ui.ease(&self.root, "Opacity", 0.0, 100);
        };
        let mut steps = scene(self.animal, mood, from, self.reach);
        // It had fallen asleep before it could be seen.
        if !moves || (mood == Mood::Asleep && was.is_none()) {
            let at = quiet(mood, steps.len());
            steps = steps.split_off(at);
            steps.truncate(1);
        }
        let film = Film::pet(self.animal, &steps);
        self.own.load(ui, &film, !matches!(mood, Mood::Asleep | Mood::Play(_)))?;
        if let Some(thing) = Film::thing(&steps) {
            self.thing.load(ui, &thing, false)?;
        }
        (self.path, self.since) = (film.across, Instant::now());
        if was.is_none() { ui.ease(&self.root, "Opacity", 1.0, 220) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::pet::{GLAD, NEWS};
    use std::time::Duration;
    use Mood::*;

    const MOODS: [Mood; 6] = [Asleep, Awake, Dance, Cheer, Sulk, Glad];
    /// As far as it can go on a bar with nothing else on it.
    const FAR: i32 = 17;

    /// Every pet with each of its games, and whether that needs room.
    fn games() -> impl Iterator<Item = (Animal, Act, bool)> {
        Animal::ALL.into_iter().flat_map(|a| Act::of(a).iter().enumerate().map(move |(i, act)| (a, *act, i > 0)))
    }

    /// How far it can go where it plays this.
    fn rooms(needs: bool) -> &'static [i32] {
        if needs { &[SOME, 15, FAR, 20] } else { &[0, 2, SOME, FAR, 20] }
    }

    fn film(animal: Animal, mood: Mood) -> Film {
        Film::pet(animal, &scene(animal, mood, 0, FAR))
    }

    #[test]
    fn every_pet_can_do_everything() {
        for animal in Animal::ALL {
            for mood in MOODS.into_iter().chain(Act::of(animal).iter().map(|act| Play(*act))) {
                let film = film(animal, mood);
                // All of them side by side have to fit a surface, also at 300%.
                assert!((6..=16384 / (6 * COLUMNS)).contains(&film.drawings.len()), "{animal:?} {mood:?}");
                assert!(film.steps.iter().all(|s| s.1 >= 5 && (s.0 as usize) < film.drawings.len()), "{animal:?} {mood:?}");
            }
        }
        // Large in the settings, also at 300%.
        for animal in Animal::ALL {
            let film = Film::preview(animal, true);
            assert!((20..=16384 / (12 * COLUMNS)).contains(&film.drawings.len()), "{animal:?} {}", film.drawings.len());
            assert_eq!(Film::preview(animal, false).drawings.len(), 1);
        }
        // And each looks like itself.
        let all = Animal::ALL.map(Animal::portrait);
        assert!((0..all.len()).all(|i| !all[..i].contains(&all[i])));
    }

    #[test]
    fn what_it_does_for_a_moment_is_over_with_its_mood() {
        for (mood, long) in [(Glad, GLAD), (Cheer, NEWS), (Sulk, NEWS)] {
            for animal in Animal::ALL {
                assert_eq!(Duration::from_millis(u64::from(film(animal, mood).time()) * 10), long, "{animal:?} {mood:?}");
            }
        }
        // From wherever it begins, and with much room, little or none.
        for (animal, act, needs) in games() {
            for (from, reach) in rooms(needs).iter().flat_map(|r| [(0, *r), (*r, *r), (-r, *r), (r / 3, *r)]) {
                let time: u32 = scene(animal, Play(act), from, reach).iter().map(|s| s.0).sum();
                assert_eq!(Duration::from_millis(u64::from(time) * 10), act.lasts(), "{animal:?} {act:?} {from} {reach}");
            }
        }
    }

    #[test]
    fn it_goes_step_by_step_and_stays_on_the_bar() {
        assert!(reach(BESIDE) == 0 && reach(126.0) == FAR && reach(9999.0) == 20);
        for (animal, act, needs) in games() {
            for (reach, from) in rooms(needs).iter().flat_map(|r| [(*r, 0), (*r, *r), (*r, -r)]) {
                let steps = scene(animal, Play(act), from, reach);
                let what = format!("{animal:?} {act:?} {reach} {from}");
                assert!(steps.iter().all(|s| s.1.at.abs() <= reach), "{what}");
                assert!(steps.windows(2).all(|s| (s[1].1.at - s[0].1.at).abs() <= 2), "{what}");
                // It is home again at the end, without what it plays with.
                let end = steps[steps.len() - 1].1;
                assert!(end.at == 0 && end.with.is_none(), "{what}");
                for two in steps.windows(2) {
                    // Nothing jumps from place to place.
                    if let (Some((_, a)), Some((_, b))) = (two[0].1.with, two[1].1.with) {
                        let far = (a.0 - b.0).abs().max((a.1 - b.1).abs());
                        assert!(far <= 6, "{what}: {a:?} {b:?}");
                    }
                }
                // Nor does it cover what is beside the pet. What needs room is
                // only played where there is nothing.
                for (thing, (x, y)) in steps.iter().filter(|_| !needs).filter_map(|s| s.1.with) {
                    for (i, _) in thing.draw().dots().filter(|(_, j)| (0..ROWS as i32).contains(&(y + j))) {
                        assert!((-reach - 1..=reach + 24).contains(&(x + i)), "{what}: {}", x + i);
                    }
                }
            }
        }
    }

    #[test]
    fn one_drawing_shows_at_any_time() {
        let all = MOODS.map(|mood| (Animal::Capybara, mood)).into_iter().chain(games().map(|(animal, act, _)| (animal, Play(act))));
        for (animal, mood) in all {
            let film = film(animal, mood);
            let keys = keys(&film.steps);
            assert!(keys[0].0 == 0.0 && keys[keys.len() - 1].0 == 1.0, "{mood:?}");
            assert!(keys.windows(2).all(|k| k[0].0 < k[1].0), "{mood:?} {keys:?}");
            // It stays while its step lasts, and the next takes over at once.
            assert!(keys.chunks(2).all(|k| k[0].1 == k[1].1), "{mood:?}");
            assert!(keys[1..keys.len() - 1].chunks(2).all(|k| k[1].0 - k[0].0 < SNAP * 1.1), "{mood:?}");
        }
    }

    #[test]
    fn it_is_sharp_and_fits_the_bar_at_any_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
            let dot = dot(scale);
            assert!(dot >= 1.0 && dot.fract() == 0.0, "{scale}");
            let (w, h) = (dot * COLUMNS as f32 / scale, dot * ROWS as f32 / scale);
            assert!(w + BESIDE <= ROOM && h <= PILL && h > 25.0, "{scale}: {w} {h}");
        }
    }

    #[test]
    fn its_picture_has_all_drawings_side_by_side() {
        for (film, dot) in [(film(Animal::Fox, Cheer), 1), (film(Animal::Otter, Asleep), 2), (film(Animal::Owl, Glad), 5)] {
            let (pixels, (wide, high)) = film.strip(dot);
            assert_eq!((wide as usize, high as usize), (COLUMNS * dot * film.drawings.len(), ROWS * dot));
            for (at, p) in pixels.chunks(4).enumerate() {
                let (x, y) = (at % wide as usize / dot, at / wide as usize / dot);
                let ink = film.drawings[x / COLUMNS].ink(x % COLUMNS, y);
                assert_eq!(u32::from_le_bytes([p[0], p[1], p[2], p[3]]), ink.map_or(0, |ink| ink | 0xff00_0000), "{x} {y}");
            }
        }
    }

    #[test]
    fn it_never_covers_what_is_on_the_bar() {
        let half = DOT * COLUMNS as f32 / 2.0;
        for parts in [PILL, 204.0, 370.0] {
            // The bar as wide as its parts and the pet, which are at its start.
            let bar = (100.0, 100.0 + parts + ROOM);
            let (middle, own) = perch(bar, ROOM);
            assert!(middle - half >= bar.0 + parts && middle + half <= bar.1 && own == (bar.0 + parts, bar.1));
        }
        let (middle, own) = perch((100.0, 226.0), 0.0);
        assert!(middle == 163.0 && own.0 <= middle - half && own.1 >= middle + half);
    }

    /// What is on the screen, dot by dot. Nothing is black, as the bar is.
    #[cfg(target_os = "linux")]
    fn seen(ui: &Ui, main: &Shape, (left, top): (u32, u32)) -> Vec<String> {
        ui.c.advance();
        let mut to = tiny_skia::Pixmap::new(200, 60).unwrap();
        ui.c.render(&main.root, &mut to);
        let dot = |i: u32| {
            let (x, y) = (left + i % COLUMNS as u32 * 2, top + i / COLUMNS as u32 * 2);
            let p = to.pixel(x, y).unwrap();
            // All of a dot has one colour.
            assert!((0..4).all(|i| to.pixel(x + i % 2, y + i / 2) == Some(p)), "{x} {y}");
            format!("{:02x}{:02x}{:02x}", p.red(), p.green(), p.blue())
        };
        (0..(COLUMNS * ROWS) as u32).map(dot).collect()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn it_looks_as_drawn_and_holds_still_without_animations() {
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        let mut ui = Ui::new(Compositor::new().unwrap(), 1.0, false, None).unwrap();
        let main = Shape::new(&ui, (200.0, 60.0), 100.0, (160.0, PILL)).unwrap();
        let mut pet = Pet::new(&ui, &main, Animal::Capybara).unwrap();
        pet.place(&ui, 100.0, 0.0, 0).unwrap();
        let at = (80, 0);
        let shown = |mood, step: usize| {
            let (_, pose, air) = &scene(Animal::Capybara, mood, 0, 0)[step];
            let letters = Animal::Capybara.draw(pose, air).letters();
            letters.into_iter().map(|l| if l == "-" { "000000".into() } else { l }).collect::<Vec<_>>()
        };
        assert!(seen(&ui, &main, at).iter().all(|dot| dot == "000000"));
        for mood in MOODS {
            pet.play(&ui, Some(mood)).unwrap();
            ui.c.advance();
            wait(240);
            assert!(seen(&ui, &main, at) == shown(mood, quiet(mood, scene(Animal::Capybara, mood, 0, 0).len())), "{mood:?}");
            // Nothing is left to draw.
            assert!(!ui.c.advance(), "{mood:?}");
        }
        ui.motion = true;
        pet.play(&ui, Some(Dance)).unwrap();
        assert!(ui.c.advance());
        // The third step is from 0.19 to 0.31 seconds.
        wait(250);
        assert!(seen(&ui, &main, at) == shown(Dance, 2));
        // Hidden, it rests even with animations, and it is asleep at once if it
        // was when it comes back.
        pet.play(&ui, None).unwrap();
        wait(140);
        ui.c.advance();
        assert!(!ui.c.advance());
        pet.play(&ui, Some(Asleep)).unwrap();
        ui.c.advance();
        wait(240);
        assert!(seen(&ui, &main, at) == shown(Asleep, scene(Animal::Capybara, Asleep, 0, 0).len() - 1) && !ui.c.advance());
    }

    /// Falling asleep before one's eyes takes a moment, and then nothing moves.
    #[cfg(target_os = "linux")]
    #[test]
    fn it_falls_asleep_and_then_lies_still() {
        let ui = Ui::new(Compositor::new().unwrap(), 1.0, true, None).unwrap();
        let main = Shape::new(&ui, (200.0, 60.0), 100.0, (160.0, PILL)).unwrap();
        let mut pet = Pet::new(&ui, &main, Animal::Bear).unwrap();
        pet.play(&ui, Some(Awake)).unwrap();
        pet.play(&ui, Some(Asleep)).unwrap();
        assert!(ui.c.advance());
        let long = u64::from(film(Animal::Bear, Asleep).time()) * 10;
        std::thread::sleep(Duration::from_millis(long + 60));
        ui.c.advance();
        assert!(!ui.c.advance());
    }
}
