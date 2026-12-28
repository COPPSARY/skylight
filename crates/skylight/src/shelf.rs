//! The shelf on the island: when it opens, and what is done with what is on it.

use super::*;
use crate::i18n::{fill, tr};
use crate::sources::media::Art;
use crate::sources::notices::{self, Notice as Said};
use crate::sources::phone;
use crate::sources::shelf::{self as things, News, Thing};
use crate::views::phone::Press;
use crate::views::shelf::Shelf;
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
            crate::catch::stop();
            phone::stop();
            self.hauling = false;
            if let Some(view) = &mut self.views.shelf {
                view.change(&self.ui, |list| list.remove(|_| true))?;
                view.offer(&self.ui, false)?;
            }
            self.state.set_ready(Kind::Shelf, false);
            // Closes it, should it be open.
            self.state.set_live(Kind::Shelf, false);
            return Ok(());
        }
        if self.views.shelf.is_none() {
            self.views.shelf = Some(Shelf::new(&self.ui, &self.main, &self.bubble)?);
        }
        if !self.config.shelf_phone {
            phone::stop();
        }
        if let Some(view) = &mut self.views.shelf {
            view.offer(&self.ui, self.config.shelf_phone)?;
        }
        self.picture_things();
        self.state.set_ready(Kind::Shelf, true);
        self.follow_shelf();
        crate::catch::start(self.windows.input, self.config.shelf_copies)?;
        Ok(())
    }

    /// On the closed island only while something is on it, or a phone is connected.
    fn follow_shelf(&mut self) {
        let any = self.views.shelf.as_ref().is_some_and(|v| !v.items().is_empty() || v.phone().joined());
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
    pub(super) fn shelf_changed(&mut self) -> Result<()> {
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
            News::Thumb(id, thumb) => {
                let newest = view.items().first().is_some_and(|i| i.id == id);
                if let (true, Some(notice), Some(thumb)) = (newest, &mut self.views.notice, &thumb) {
                    notice.pictured(&self.ui, thumb)?;
                }
                view.picture(&self.ui, id, thumb)
            }
            News::Peeked(seen) => view.peeked(&self.ui, *seen),
            News::Missing(ids) => {
                let before = view.items().len();
                view.change(&self.ui, |list| list.missing(&ids))?;
                if view.items().len() != before { self.shelf_changed() } else { Ok(()) }
            }
        }
    }

    /// Whether the island stays open, for a phone that is about to come in.
    pub(super) fn dialing(&self) -> bool {
        self.state.view() == View::Expanded(Kind::Shelf) && self.views.shelf.as_ref().is_some_and(|v| v.phone().waits())
    }

    pub(super) fn phoned(&mut self, news: phone::News) -> Result<()> {
        // It may have been on its way when this was switched off.
        if !self.config.shelf || !self.config.shelf_phone {
            return Ok(());
        }
        match news {
            // Not each of them opens the island. That one is on its way is seen on the pill.
            phone::News::Arrived(path) => {
                let Some(view) = &mut self.views.shelf else { return Ok(()) };
                view.change(&self.ui, |list| list.add(vec![Thing::File(path)], false))?;
                self.picture_things();
                self.follow_shelf();
                self.shelf_changed()
            }
            phone::News::All(name, many) => self.sent(&name, many),
            phone::News::Stage(stage) => {
                let Some(view) = &mut self.views.shelf else { return Ok(()) };
                let knocks = view.phoned(&self.ui, stage)?;
                self.shelf_changed()?;
                if knocks { self.alert(Kind::Shelf) } else { Ok(()) }
            }
        }
    }

    /// Says that all files of a phone are there, unless they are being looked at.
    fn sent(&mut self, name: &str, many: usize) -> Result<()> {
        self.stocked = Some(Instant::now());
        let Some(view) = &mut self.views.shelf else { return Ok(()) };
        if self.state.view() == View::Expanded(Kind::Shelf) && self.hover {
            return view.arrived(&self.ui);
        }
        // The newest are at the front.
        let new = view.items().iter().take(many);
        let icon = new.clone().find_map(|i| i.thumb.clone()).map(|(pixels, side)| Art { pixels, side, accent: Default::default() });
        let title = if many == 1 { fill(tr("{} sent a file"), &[("", &name)]) } else { fill(tr("{name} sent {count} files"), &[("name", &name), ("count", &many)]) };
        let body = new.last().filter(|_| many == 1).map_or_else(|| tr("Click to see them on your shelf").into(), |i| i.what.name());
        self.notice(Said { id: notices::PHONE.into(), title, body, icon, round: false })
    }

    /// The card says that files came, and was clicked.
    pub(super) fn show_sent(&mut self) -> Result<()> {
        self.state.open(Kind::Shelf);
        self.shown = None;
        self.start(Timer::Close, KEYED);
        self.refresh()
    }

    /// Opens the shelf with the code for a phone on it.
    pub(super) fn dial_phone(&mut self) -> Result<()> {
        let Some(view) = &mut self.views.shelf else { return Ok(()) };
        view.connect(&self.ui)?;
        self.state.reveal();
        self.state.open(Kind::Shelf);
        self.shown = None;
        self.shelf_wanted()?;
        self.start(Timer::Close, KEYED);
        self.refresh()
    }

    fn dial(&mut self, press: Press) {
        match press {
            Press::Start => phone::start(phone::folder(&self.config.phone_folder)),
            Press::Permit => phone::permit(phone::folder(&self.config.phone_folder)),
            Press::LetIn => phone::let_in(),
            Press::Stop => phone::stop(),
            Press::Copy => {
                if let Some(phone::Stage::Code(address)) = self.views.shelf.as_ref().and_then(|v| v.phone().stage.as_ref()) {
                    crate::window::copy(self.windows.input, address);
                }
            }
            Press::Back => {}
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
            Some(Want::Copy(some)) => _ = crate::catch::copy(&some),
            Some(Want::Open(one)) => crate::catch::open(&one),
            Some(Want::Drag(some)) => {
                self.dragging = crate::drag::start_things(self.windows.input, some);
                self.stocked = None;
            }
            Some(Want::Phone(press)) => {
                self.dial(press);
                return self.shelf_changed();
            }
            None => {}
        }
        // Something may have been taken off.
        self.follow_shelf();
        Ok(())
    }
}
