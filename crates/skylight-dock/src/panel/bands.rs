//! Something tall in a low place. It is made of bands, and only those that can be
//! seen are drawn, with a few more above and below. So a long list costs little.

use crate::motion::{Layer, Ui};
use crate::render::Canvas;
use crate::scroll::Scroll;
use std::collections::HashMap;
use std::ops::Range;
use windows::core::Result;
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual};

type Area = (f32, f32, f32, f32);

pub struct Bands {
    pub root: ContainerVisual,
    inner: ContainerVisual,
    /// Where it is, in DIPs from the corner of the pane.
    pub at: Area,
    /// Where each band begins, and how high it is.
    all: Vec<(f32, f32)>,
    there: HashMap<usize, (Layer, ContainerVisual)>,
    pub scroll: Scroll,
}

/// The bands of which some is between two heights.
fn between(all: &[(f32, f32)], from: f32, to: f32) -> Range<usize> {
    let first = all.iter().position(|b| b.0 + b.1 > from).unwrap_or(all.len());
    let last = all.iter().rposition(|b| b.0 < to).map_or(0, |l| l + 1);
    first..last.max(first)
}

/// What comes by on the way from one place to another, with a little more at both ends.
fn way(now: f32, to: f32, high: f32) -> (f32, f32) {
    (now.min(to) - high * 0.6, now.max(to) + high * 1.6)
}

impl Bands {
    /// `around` is how far the pane is from the corner of its window.
    pub fn new(ui: &Ui, at: Area, around: f32) -> Result<Self> {
        let (root, inner) = (ui.c.CreateContainerVisual()?, ui.c.CreateContainerVisual()?);
        root.SetOffset(ui.v3((around + at.0, around + at.1)))?;
        root.SetSize(ui.v2((at.2, at.3)))?;
        root.SetClip(&ui.c.CreateInsetClip()?)?;
        root.Children()?.InsertAtTop(&inner)?;
        Ok(Self { root, inner, at, all: vec![], there: HashMap::new(), scroll: Scroll::default() })
    }

    /// What is in it now. All of it is drawn anew.
    pub fn set(&mut self, ui: &Ui, heights: impl Iterator<Item = f32>) -> Result<()> {
        let mut y = 0.0;
        self.all = heights.map(|h| {
            y += h;
            (y - h, h)
        }).collect();
        self.forget()?;
        self.go(ui, self.scroll.to(), false).map(|_| ())
    }

    pub fn forget(&mut self) -> Result<()> {
        self.there.clear();
        self.inner.Children()?.RemoveAll()
    }

    pub fn tall(&self) -> f32 {
        self.all.last().map_or(0.0, |b| b.0 + b.1)
    }

    /// Goes there, as far as there is something. True if that is another place.
    pub fn go(&mut self, ui: &Ui, to: f32, finger: bool) -> Result<bool> {
        let most = self.tall() - self.at.3;
        self.scroll.go(ui, &self.inner, to, most, finger)
    }

    /// Where to scroll to, so that a place in it can be seen.
    pub fn reach(&self, (_, y, _, h): Area) -> f32 {
        const AIR: f32 = 8.0;
        self.scroll.to().max(y + h + AIR - self.at.3).min((y - AIR).max(0.0))
    }

    /// The part of a place in it that is seen while it is scrolled to `at`, in DIPs from
    /// the corner of the pane.
    pub fn seen(&self, (x, y, w, h): Area, at: f32) -> Area {
        let top = self.at.1 + y - at;
        let (from, to) = (top.max(self.at.1), (top + h).min(self.at.1 + self.at.3));
        // Nobody can point at one that is out of sight.
        if to <= from { (0.0, -9000.0, 0.0, 0.0) } else { (self.at.0 + x, from, w, to - from) }
    }

    pub fn near(&self) -> Range<usize> {
        let (from, to) = way(self.scroll.now(), self.scroll.to(), self.at.3);
        between(&self.all, from, to)
    }

    /// Draws those that came near, and lets go of those that are far now.
    pub fn fill(
        &mut self, ui: &Ui, draw: impl Fn(usize, &Canvas) -> Result<()>, pictures: impl Fn(usize) -> Vec<(Area, CompositionSurfaceBrush)>,
    ) -> Result<()> {
        let near = self.near();
        let children = self.inner.Children()?;
        for (i, (layer, pics)) in std::mem::take(&mut self.there) {
            if near.contains(&i) {
                self.there.insert(i, (layer, pics));
            } else {
                children.Remove(&layer.visual)?;
                children.Remove(&pics)?;
            }
        }
        for i in near {
            if self.there.contains_key(&i) {
                continue;
            }
            let (y, h) = self.all[i];
            let layer = ui.layer((self.at.2, h), |c| draw(i, c))?;
            layer.visual.SetOffset(ui.v3((0.0, y)))?;
            layer.visual.SetOpacity(1.0)?;
            let pics = ui.c.CreateContainerVisual()?;
            pics.SetOffset(ui.v3((0.0, y)))?;
            children.InsertAtBottom(&layer.visual)?;
            children.InsertAtTop(&pics)?;
            for ((x, y, w, h), brush) in pictures(i) {
                let v = ui.c.CreateSpriteVisual()?;
                v.SetSize(ui.v2((w, h)))?;
                v.SetOffset(ui.v3((x, y)))?;
                v.SetBrush(&brush)?;
                pics.Children()?.InsertAtTop(&v)?;
            }
            self.there.insert(i, (layer, pics));
        }
        Ok(())
    }

    /// This one has to be drawn anew.
    pub fn lose(&mut self, i: usize) -> Result<()> {
        let Some((layer, pics)) = self.there.remove(&i) else { return Ok(()) };
        self.inner.Children()?.Remove(&layer.visual)?;
        self.inner.Children()?.Remove(&pics)
    }

    pub fn there(&self) -> Vec<usize> {
        self.there.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bands_in_sight_are_drawn() {
        let all: Vec<(f32, f32)> = (0..50).map(|i| (i as f32 * 90.0, 90.0)).collect();
        assert_eq!(between(&all, 0.0, 180.0), 0..2);
        assert_eq!(between(&all, 100.0, 300.0), 1..4);
        assert_eq!(between(&all, -500.0, 10.0), 0..1);
        assert_eq!(between(&all, 4400.0, 9000.0), 48..50);
        assert!(between(&[], 0.0, 500.0).is_empty());
    }

    /// However fast it goes, nothing on the way is missing.
    #[test]
    fn all_that_comes_by_is_drawn() {
        let all: Vec<(f32, f32)> = (0..50).map(|i| (i as f32 * 90.0, 90.0)).collect();
        for (now, to) in [(0.0, 3000.0), (3000.0, 0.0), (900.0, 900.0)] {
            let (a, b) = way(now, to, 400.0);
            let drawn = between(&all, a, b);
            let mut at = now.min(to);
            while at <= now.max(to) {
                let seen = between(&all, at, at + 400.0);
                assert!(drawn.start <= seen.start && drawn.end >= seen.end, "{now} {to} {at}");
                at += 50.0;
            }
        }
    }
}
