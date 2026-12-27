//! Christmas decorations inside the island, behind what is written on it: a
//! string of lights along the top, and trees that stand at the bottom while it
//! is open. The lights take turns then. In a closed island nothing moves.

use crate::render::icons::{self, Icon};
use crate::ui::{ms, Canvas, Ui};
use crate::views::parts::tinted;
use windows::core::Result;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

type Point = (f32, f32);
type Ink = (f32, f32, f32);

/// The string: its size, how many bows it hangs in, and how deep they are.
const STRING: Point = (404.0, 26.0);
const BOWS: usize = 5;
const SAG: f32 = 8.0;
/// Lights on each bow.
const EACH: usize = 4;
/// Its size in a closed island, where the text is close.
const SMALL: f32 = 0.42;
/// Room for the trees. They stand in the middle, in the gap between names on the
/// left and notes on the right, and below the sliders of the player.
const WOOD: Point = (120.0, 64.0);
/// They stay in the background.
const FAINT: f32 = 0.8;
/// Trees: middle, size, and whether it is decorated. The first are behind.
const TREES: [(f32, f32, bool); 3] = [(25.0, 30.0, false), (95.0, 34.0, false), (60.0, 54.0, true)];

pub const INKS: [Ink; 5] = [(1.0, 0.8, 0.3), (0.35, 0.9, 0.45), (1.0, 0.35, 0.3), (0.4, 0.75, 1.0), (1.0, 0.95, 0.85)];
const GOLD: Ink = (1.0, 0.82, 0.32);
/// The three layers of a tree from the lowest, which is the darkest.
const LAYERS: [(&Icon, Ink); 3] = [
    (&icons::TREE_LOW, (0.05, 0.33, 0.19)), (&icons::TREE_MIDDLE, (0.07, 0.41, 0.23)), (&icons::TREE_TOP, (0.1, 0.5, 0.28)),
];
/// Lights on the tree, on the grid of its icons.
const ON_TREE: [Point; 11] = [
    (12.2, 6.4), (10.3, 8.9), (13.9, 9.1), (8.6, 13.4), (11.8, 12.4), (15.3, 13.6), (6.6, 18.6), (9.9, 17.2),
    (12.9, 19.0), (15.4, 17.0), (17.8, 18.9),
];

/// Where the string is, `part` of the way along.
fn string(part: f32) -> Point {
    let bow = (part * BOWS as f32).fract();
    (2.0 + part * (STRING.0 - 4.0), 1.0 + SAG * 4.0 * bow * (1.0 - bow))
}

/// The lights on it, and their colours.
fn lights() -> impl Iterator<Item = (Point, Ink)> {
    (0..BOWS * EACH).map(|i| (string((i as f32 + 0.5) / (BOWS * EACH) as f32), INKS[i % INKS.len()]))
}

/// A point on the grid of a tree's icons.
fn on((x, size, _): (f32, f32, bool), at: Point) -> Point {
    (x + (at.0 - 12.0) * size / 24.0, WOOD.1 + (at.1 - 24.0) * size / 24.0)
}

fn bulb(c: &Canvas, (x, y): Point, ink: Ink, lit: bool) -> Result<()> {
    if lit {
        for (radius, alpha) in [(8.5, 0.1), (6.5, 0.14), (4.8, 0.2)] {
            c.disc((x, y + 5.0), radius, &c.color(ink, alpha)?);
        }
    } else {
        c.card((x - 1.3, y - 0.6, 2.6, 2.6), 0.8, &c.color((0.12, 0.2, 0.14), 1.0)?);
    }
    c.card((x - 2.3, y + 1.6, 4.6, 7.0), 2.3, &c.color(ink, if lit { 1.0 } else { 0.4 })?);
    if lit {
        c.disc((x - 0.6, y + 4.0), 0.9, &c.white(0.8)?);
    }
    Ok(())
}

fn bauble(c: &Canvas, at: Point, ink: Ink, lit: bool) -> Result<()> {
    if lit {
        for (radius, alpha) in [(4.2, 0.12), (3.0, 0.2)] {
            c.disc(at, radius, &c.color(ink, alpha)?);
        }
    }
    c.disc(at, 1.6, &c.color(if lit { ink } else { (ink.0 * 0.6, ink.1 * 0.6, ink.2 * 0.6) }, 1.0)?);
    if lit {
        c.disc((at.0 - 0.5, at.1 - 0.5), 0.5, &c.white(0.85)?);
    }
    Ok(())
}

/// Draws a tree that stands here.
pub fn plant(c: &Canvas, (x, ground): Point, size: f32, dressed: bool) -> Result<()> {
    let unit = size / 24.0;
    let middle = (x, ground - size / 2.0);
    c.card((x - 1.4 * unit, ground - 4.0 * unit, 2.8 * unit, 4.0 * unit), 0.0, &c.color((0.3, 0.17, 0.1), 1.0)?);
    for (icon, ink) in LAYERS {
        tinted(c, icon, middle, size, ink, 1.0)?;
    }
    if dressed {
        tinted(c, &icons::TREE_GARLAND, middle, size, GOLD, 0.9)?;
        tinted(c, &icons::STAR, (x, ground - 21.7 * unit), size * 0.27, GOLD, 1.0)
    } else {
        tinted(c, &icons::TREE_SNOW, middle, size, (0.95, 0.97, 1.0), 0.9)
    }
}

pub struct Tree {
    pub root: ContainerVisual,
    /// Has to be kept at the top, in the middle.
    pub top: ContainerVisual,
    /// Has to be kept at the bottom, in the middle.
    pub floor: ContainerVisual,
    string: ContainerVisual,
    wood: ContainerVisual,
    /// The two halves of the lights, lit.
    lit: [Vec<SpriteVisual>; 2],
    /// Whether the island is open, once that is known.
    open: Option<bool>,
}

impl Tree {
    pub fn new(ui: &Ui) -> Result<Self> {
        let c = &ui.c;
        let picture = |size: Point, draw: &dyn Fn(&Canvas) -> Result<()>| -> Result<SpriteVisual> {
            let (v, brush) = (c.CreateSpriteVisual()?, c.CreateSurfaceBrush()?);
            brush.SetSurface(&ui.gpu.surface(size, ui.scale, |dc| draw(&Canvas { dc, text: &ui.text }))?)?;
            v.SetSize(ui.v2(size))?;
            v.SetBrush(&brush)?;
            Ok(v)
        };
        let part = || c.CreateContainerVisual();
        let (root, top, floor, string_, wood) = (part()?, part()?, part()?, part()?, part()?);
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        for (on, what) in [(&top, &string_), (&floor, &wood)] {
            root.Children()?.InsertAtTop(on)?;
            on.Children()?.InsertAtTop(what)?;
        }
        let hung = picture(STRING, &|c| {
            let ink = c.color((0.06, 0.24, 0.14), 1.0)?;
            let steps = BOWS * 12;
            for i in 0..steps {
                c.line(string(i as f32 / steps as f32), string((i + 1) as f32 / steps as f32), 1.3, &ink)?;
            }
            lights().try_for_each(|(at, ink)| bulb(c, at, ink, false))
        })?;
        let trees = picture(WOOD, &|c| {
            TREES.into_iter().try_for_each(|(x, size, dressed)| plant(c, (x, WOOD.1), size, dressed))?;
            ON_TREE.iter().enumerate().try_for_each(|(i, at)| bauble(c, on(TREES[2], *at), INKS[i % INKS.len()], false))
        })?;
        let mut lit = [vec![], vec![]];
        for (half, all) in lit.iter_mut().enumerate() {
            all.push(picture(STRING, &|c| {
                lights().skip(half).step_by(2).try_for_each(|(at, ink)| bulb(c, at, ink, true))
            })?);
            all.push(picture(WOOD, &|c| {
                let of = ON_TREE.iter().enumerate().skip(half).step_by(2);
                of.into_iter().try_for_each(|(i, at)| bauble(c, on(TREES[2], *at), INKS[i % INKS.len()], true))
            })?);
        }
        for (i, (on, plain, at)) in [(&string_, hung, (-STRING.0 / 2.0, 0.0)), (&wood, trees, (-WOOD.0 / 2.0, -WOOD.1))].into_iter().enumerate() {
            for v in [&plain, &lit[0][i], &lit[1][i]] {
                v.SetOffset(ui.v3(at))?;
                on.Children()?.InsertAtTop(v)?;
            }
        }
        wood.SetOpacity(0.0)?;
        Ok(Self { root, top, floor, string: string_, wood, lit, open: None })
    }

    /// The trees grow when the island opens.
    pub fn fit(&mut self, ui: &Ui, open: bool) -> Result<()> {
        if self.open == Some(open) {
            return Ok(());
        }
        let first = self.open.replace(open).is_none();
        let zoom = |to: f32| Vector3 { x: to, y: to, z: 1.0 };
        for (v, to) in [(&self.string, if open { 1.0 } else { SMALL }), (&self.wood, if open { 1.0 } else { 0.3 })] {
            if first || !ui.motion {
                v.SetScale(zoom(to))?;
            } else {
                ui.spring_v3(v, "Scale", zoom(to))?;
            }
        }
        ui.ease(&self.wood, "Opacity", if open { FAINT } else { 0.0 }, if open { 260 } else { 120 })?;
        self.twinkle(ui, open && ui.motion)
    }

    /// Lets the two halves of the lights take turns, or lights them all.
    fn twinkle(&self, ui: &Ui, on: bool) -> Result<()> {
        for (half, all) in self.lit.iter().enumerate() {
            for v in all {
                v.StopAnimation(&"Opacity".into())?;
                v.SetOpacity(1.0)?;
                if !on {
                    continue;
                }
                let a = ui.c.CreateScalarKeyFrameAnimation()?;
                let (from, to) = if half == 0 { (1.0, 0.1) } else { (0.1, 1.0) };
                for (at, lit) in [(0.0, from), (0.38, from), (0.5, to), (0.88, to), (1.0, from)] {
                    a.InsertKeyFrame(at, lit)?;
                }
                a.SetDuration(ms(3200))?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                v.StartAnimation(&"Opacity".into(), &a)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::EXPANDED_WIDTH;

    #[test]
    fn the_string_stays_above_the_text() {
        for ((x, y), _) in lights() {
            // With its glow, and clear of the round corners.
            assert!(x > 8.0 && x < STRING.0 - 8.0 && y + 13.5 < STRING.1, "{x} {y}");
            // In a closed island, the text starts about here.
            assert!((y + 8.6) * SMALL < 9.0);
        }
        assert!(STRING.0 / 2.0 < EXPANDED_WIDTH / 2.0 - 20.0);
    }

    #[test]
    fn the_trees_stand_between_the_labels() {
        for tree in TREES {
            let (left, right) = (on(tree, (2.5, 0.0)).0, on(tree, (21.5, 0.0)).0);
            assert!(left > 0.0 && right < WOOD.0 && on(tree, (0.0, 0.0)).1 >= 10.0);
        }
        assert!(ON_TREE.iter().all(|at| (0.0..WOOD.0).contains(&on(TREES[2], *at).0)));
        // The volume slider is this far above the bottom, and notes start here.
        assert!(on(TREES[2], (0.0, 1.0)).1 > WOOD.1 - 53.0 && WOOD.0 / 2.0 < 78.0);
    }
}
