//! The pet comes up in a card of its own: once in a while, and to say hello
//! when it has just moved in.

use super::pet::{dot, Film, Reel};
use super::play::{Play, Step};
use super::{left, nature, Activity, Form, Pointer, PILL};
use crate::i18n::tr;
use crate::island::pet::Why;
use crate::pets::{Air, Animal, Eye, Mouth, Paw, Pose, CALM, COLUMNS, HAPPY, ROWS};
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::ui::{Layer, Ui};
use std::time::Duration;
use windows::core::Result;
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::*;

/// How long the card stays open.
pub const STAYS: Duration = Duration::from_secs(6);
const SIZE: (f32, f32) = (330.0, 96.0);
const PAD: f32 = 24.0;
/// What is left below the drawings.
const BELOW: f32 = 8.0;
/// Its dots are so many times as large as on the bar.
const LARGE: f32 = 2.0;
/// The first is for when it moves in.
pub const SAYS: [&str; 8] = [
    "Hello!", "Just saying hi", "Had some water yet?", "Look what I can do", "Time to stretch?", "You are doing great",
    "Take a little break?", "I was thinking of you",
];
/// When it has just got a name.
pub const NAMED: &str = "I like that name!";
/// When an AI tool is done, and when a notification came.
pub const DONE: [&str; 3] = ["Your AI is done!", "All finished!", "Come and have a look!"];
pub const NOTICED: [&str; 3] = ["Something new for you!", "Did you see that?", "You got a notification!"];

pub struct Visit {
    card: Layer,
    bubble: Layer,
    root: ContainerVisual,
    reel: Reel,
    animal: Animal,
    /// Which of its three ways to come.
    way: usize,
    open: bool,
}

/// What it says the next time. The greeting is only for the first.
fn says(why: Why, times: usize) -> &'static str {
    match why {
        Why::Named => NAMED,
        Why::Done => DONE[times % DONE.len()],
        Why::Notice => NOTICED[times % NOTICED.len()],
        _ if times == 0 => SAYS[0],
        _ => SAYS[1 + (times - 1) % (SAYS.len() - 1)],
    }
}

/// It dances when something is done, and has a look first after a notification.
fn way(why: Why, times: usize) -> usize {
    match why {
        Why::Notice => 1,
        Why::Done => 2,
        _ => times % 3,
    }
}

/// What it does, and how many dots below its place it is meanwhile.
fn comes(animal: Animal, way: usize) -> Vec<(Step, i32)> {
    let mut all: Vec<(Step, i32)> = vec![];
    // The card opens first.
    all.push(((30, CALM, vec![]), ROWS as i32));
    let mut from = ROWS as i32;
    if way == 1 {
        // It has a look first who is there.
        for (time, y, look) in [(6, 13, 0), (6, 10, 0), (34, 9, -1), (34, 9, 1), (16, 9, 0)] {
            all.push(((time, Pose { eye: Eye::Shiny, mouth: Mouth::Small, look, ..CALM }, vec![]), y));
        }
        from = 9;
    }
    // Up it jumps, with what it has brought, unless it is here to dance.
    let brings = |step| if way == 2 { (HAPPY, vec![]) } else { nature::brings(animal, step) };
    for y in [13, 8, 4, 1, -1, -1].into_iter().filter(|y| *y < from) {
        let (pose, with) = brings(0);
        let paws = if way == 2 { (Paw::Up, Paw::Up) } else { (pose.left, pose.right) };
        all.push(((5, Pose { eye: Eye::Shiny, mouth: Mouth::Open, left: paws.0, right: paws.1, hop: 1, ..pose }, with), y));
    }
    let mut p = Play::new(0, 0);
    p.add(9, Pose { tall: -1, ..HAPPY }, brings(0).1);
    if way == 2 {
        p.steps.extend(nature::dance(animal));
    } else {
        for step in 0..12 {
            let (pose, with) = brings(step);
            p.add(12, pose, with);
        }
    }
    // On the side where nothing is held up.
    let near = way == 2 || !matches!(animal, Animal::Panda | Animal::Penguin);
    for i in 0..6 {
        let (pose, mut with) = brings(i);
        with.push(Air::Heart(near, 0, (6 - 2 * i).max(0), (i as usize).min(2)));
        p.add(14, Pose { eye: Eye::Happy, blush: true, wag: i % 2, tilt: i % 2, ..pose }, with);
    }
    // It stays for as long as the card does.
    for (time, eye) in [(40, Eye::Open), (8, Eye::Half), (10, Eye::Shut), (8, Eye::Half), (20, Eye::Shiny)] {
        let (pose, with) = brings(0);
        p.add(time, Pose { eye, mouth: Mouth::Smile, foot: 0, dx: 0, lean: 0, ..pose }, with);
    }
    all.extend(p.steps.into_iter().map(|step| (step, 0)));
    all
}

fn film(animal: Animal, steps: &[(Step, i32)]) -> Film {
    Film::new((COLUMNS, ROWS), steps.iter().map(|((time, pose, air), y)| (*time, animal.draw(pose, air), (0, *y))))
}

impl Visit {
    pub fn new(ui: &Ui, main: &Shape, (animal, name): (Animal, Option<&str>), why: Why, times: usize) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetOpacity(0.0)?;
        let reel = Reel::new(ui, (COLUMNS, ROWS), dot(ui.scale) * LARGE, &root)?;
        let (w, h) = SIZE;
        let x = PAD + dot(ui.scale) * LARGE * COLUMNS as f32 / ui.scale + 16.0;
        let called = name.unwrap_or(tr(animal.name())).to_owned();
        let card = ui.still(SIZE, move |c| {
            let (says, name) = (style(16.0, 640.0, Align::Left), style(13.5, 520.0, Align::Left));
            c.text.draw(c.dc, tr(self::says(why, times)), says, (x, h / 2.0 - 21.0, w - x - 12.0, 23.0), &c.white(1.0)?)?;
            c.text.draw(c.dc, &called, name, (x, h / 2.0 + 1.0, w - x - 12.0, 20.0), &c.white(0.55)?)
        })?;
        let put = main.content.Children()?;
        put.InsertAtTop(&card.visual)?;
        put.InsertAtTop(&root)?;
        let bubble = ui.layer((PILL, PILL), |_| Ok(()))?;
        Ok(Self { card, bubble, root, reel, animal, way: way(why, times), open: false })
    }

    pub fn remove(&self, main: &Shape) -> Result<()> {
        let all = main.content.Children()?;
        all.Remove(&self.card.visual)?;
        all.Remove(&self.root)
    }
}

impl Activity for Visit {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        // Its card is painted still.
        let _ = ui;
        Ok(())
    }

    fn size(&self, _: Form) -> (f32, f32) {
        SIZE
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let open = form == Form::Expanded;
        if open && !self.open {
            // On whole pixels, as on the bar.
            let (x, high) = (left(SIZE.0), dot(ui.scale) * LARGE * ROWS as f32);
            self.card.visual.SetOffset(ui.v3((x, 0.0)))?;
            let y = ((SIZE.1 - BELOW) * ui.scale - high).round();
            self.root.SetOffset(Vector3 { x: ((x + PAD) * ui.scale).round(), y, z: 0.0 })?;
            let mut steps = comes(self.animal, self.way);
            if !ui.motion {
                // It is just there with it.
                let (pose, with) = nature::brings(self.animal, 0);
                steps = vec![((1, pose, with), 0)];
            }
            self.reel.load(ui, &film(self.animal, &steps), false)?;
        }
        self.open = open;
        ui.ease(&self.root, "Opacity", if open { 1.0 } else { 0.0 }, 140)?;
        self.card.show(ui, open)
    }

    /// Never detaches, but every activity has one.
    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, _: &Ui, _: Pointer, _: f32, _: f32) -> Result<bool> {
        Ok(false)
    }

    /// There is nothing behind it. A click only closes the card.
    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_up_and_is_done_before_the_card_closes() {
        for (animal, way) in Animal::ALL.into_iter().flat_map(|a| [(a, 0), (a, 1), (a, 2)]) {
            let steps = comes(animal, way);
            let long: u32 = steps.iter().map(|s| s.0 .0).sum();
            assert!(u128::from(long) * 10 <= STAYS.as_millis() && long > 350, "{animal:?} {way}: {long}");
            // From below the edge to its place, and it stays there.
            assert_eq!((steps[0].1, steps[steps.len() - 1].1), (ROWS as i32, 0));
            assert!(steps.windows(2).all(|s| s[1].1 <= s[0].1 || s[1].1 == 0), "{animal:?} {way}");
            // All of them side by side have to fit a surface, also at 300%.
            let wide = film(animal, &steps).strip(1).1 .0;
            assert!(wide * (dot(3.0) * LARGE) as u32 <= 16384, "{animal:?} {way}: {wide}");
        }
    }

    #[test]
    fn it_says_something_else_each_time() {
        assert_eq!(says(Why::New, 0), "Hello!");
        let round: Vec<_> = (1..SAYS.len()).map(|n| says(Why::Passing, n)).collect();
        assert!(!round.contains(&"Hello!") && (1..round.len()).all(|i| !round[..i].contains(&round[i])));
        assert_eq!(says(Why::Passing, SAYS.len()), round[0]);
        assert!((0..9).all(|n| DONE.contains(&says(Why::Done, n)) && NOTICED.contains(&says(Why::Notice, n))));
    }

    #[test]
    fn it_fits_the_card_at_any_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
            let high = dot(scale) * LARGE * ROWS as f32 / scale;
            assert!(high + BELOW <= SIZE.1 && high > 45.0, "{scale}: {high}");
        }
    }
}
