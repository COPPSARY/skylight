//! The shelf on the island: when it opens, and what is done with what is on it.

use super::*;
use crate::sources::shelf::{self as things, News, Thing};
use crate::views::shelf::Shelf;
#[cfg(windows)]
use crate::views::shelf::Want;

/// How long it stays after something arrived, and after it went elsewhere.
const ARRIVED: Duration = Duration::from_millis(2600);
const PASSED: Duration = Duration::from_millis(450);
/// Whoever opens the island this soon after comes back for it.
const BACK: Duration = Duration::from_secs(120);
/// Pixels on a side of the pictures, for each DIP.
const SHARP: f32 = 64.0;

impl App {
    /// Starts to notice what is dragged, or stops, as the settings have it.
    pub(super) fn keep_shelf(&mut self) -> Result<()> {
        if !self.config.shelf {
            #[cfg(windows)]
            crate::catch::stop();
            self.hauling = false;
            if let Some(view) = &mut self.views.shelf {
                view.change(&self.ui, |list| list.remove(|_| true))?;
            }
            self.state.set_ready(Kind::Shelf, false);
            // Closes it, should it be open.
            self.state.set_live(Kind::Shelf, false);
            return Ok(());
        }
        if self.views.shelf.is_none() {
            self.views.shelf = Some(Shelf::new(&self.ui, &self.main, &self.bubble)?);
        }
        self.picture_things();
        self.state.set_ready(Kind::Shelf, true);
        self.follow_shelf();
        #[cfg(windows)]
        crate::catch::start(self.windows.input, self.config.shelf_copies)?;
        Ok(())
    }

    /// On the closed island only while something is on it.
    fn follow_shelf(&mut self) {
        let any = self.views.shelf.as_ref().is_some_and(|v| !v.items().is_empty());
        self.state.set_live(Kind::Shelf, any && self.config.shelf);
    }

    /// The shelf, if what was just put there is what is wanted.
    pub(super) fn shelf_first(&self) -> Option<Kind> {
        let new = self.stocked.is_some_and(|at| at.elapsed() < BACK);
        (new && self.state.is_live(Kind::Shelf)).then_some(Kind::Shelf)
    }

    /// Loads the pictures that are not there yet.
    fn picture_things(&self) {
        let Some(view) = &self.views.shelf else { return };
        let new = view.items().iter().filter(|i| i.thumb.is_none()).map(|i| (i.id, i.what.clone())).collect();
        things::thumbs(new, (SHARP * self.ui.scale) as u32, self.config.shelf_icons);
    }

    /// The card may be taller or shorter now, and the bar has another number.
    fn shelf_changed(&mut self) -> Result<()> {
        self.follow_shelf();
        self.shown = None;
        self.refresh()
    }

    pub(super) fn shelf(&mut self, news: News) -> Result<()> {
        // It may have been on its way when this was switched off.
        if !self.config.shelf {
            return Ok(());
        }
        // A question that waits for an answer stays in front.
        let busy = self.unseen() || self.views.ai.as_ref().is_some_and(Ai::has_asks);
        // Where on the card the pointer is, for what is let go there.
        let at = self.cursor().map(|(x, y)| (x - self.inset(Kind::Shelf), y - self.below()));
        let Some(view) = &mut self.views.shelf else { return Ok(()) };
        match news {
            News::Near if busy => Ok(()),
            News::Near => {
                self.hauling = true;
                view.near(&self.ui, true)?;
                self.stop(Timer::Alert);
                self.stop(Timer::Open);
                self.state.alert(Kind::Shelf);
                self.shown = None;
                self.refresh()
            }
            News::Above(on) => view.above(&self.ui, on),
            News::Over => {
                view.near(&self.ui, false)?;
                // Unless they were dropped here, which was told before.
                if std::mem::take(&mut self.hauling) {
                    self.start(Timer::Alert, PASSED);
                    // The place to drop on is gone, and it may have been taller.
                    self.shown = None;
                    return self.refresh();
                }
                Ok(())
            }
            News::Dropped(all) => {
                self.hauling = false;
                if all.is_empty() {
                    view.near(&self.ui, false)?;
                } else {
                    view.land(at, all.len());
                    self.main.catch(&self.ui, crate::views::shelf::LANDS)?;
                }
                self.put(all, false)
            }
            News::Copied(all, cut) => self.put(all, cut),
            News::Thumb(id, thumb) => view.picture(&self.ui, id, thumb),
            News::Peeked(seen) => view.peeked(&self.ui, *seen),
            News::Missing(ids) => {
                let before = view.items().len();
                view.change(&self.ui, |list| list.missing(&ids))?;
                if view.items().len() != before { self.shelf_changed() } else { Ok(()) }
            }
        }
    }

    /// Adds these and shows them for a moment.
    fn put(&mut self, all: Vec<Thing>, leaving: bool) -> Result<()> {
        let Some(view) = &mut self.views.shelf else { return Ok(()) };
        if !all.is_empty() {
            view.change(&self.ui, |list| list.add(all, leaving))?;
            self.stocked = Some(Instant::now());
        }
        self.picture_things();
        self.follow_shelf();
        self.alert(Kind::Shelf)?;
        if self.state.view() == View::Expanded(Kind::Shelf) {
            self.start(Timer::Alert, ARRIVED);
            if let Some(view) = &mut self.views.shelf {
                view.arrived(&self.ui)?;
            }
        }
        Ok(())
    }

    /// Does what was asked for on the card.
    pub(super) fn shelf_wanted(&mut self) -> Result<()> {
        match self.views.shelf.as_mut().and_then(Shelf::take) {
            #[cfg(windows)]
            Some(Want::Copy(some)) => _ = crate::catch::copy(&some),
            #[cfg(windows)]
            Some(Want::Open(one)) => crate::catch::open(&one),
            #[cfg(windows)]
            Some(Want::Drag(some)) => {
                self.dragging = crate::drag::start_things(self.windows.input, some);
                self.stocked = None;
            }
            _ => {}
        }
        // Something may have been taken off.
        self.follow_shelf();
        Ok(())
    }
}
