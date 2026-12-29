//! Tells about newer versions of this app, and installs one when asked to.

use super::*;
use crate::i18n::{fill, tr};
use crate::sources::update::{self, News, State as Found, Version};
use crate::views::menu::{End, Pick, Row};
use crate::views::update::UpdateView;

/// Between tries while there is no answer.
const HOUR: Duration = Duration::from_secs(3600);

#[derive(Default)]
pub(super) struct Updates {
    pub state: Found,
    /// The day GitHub last answered, so it is asked once on each.
    answered: Option<i64>,
    /// When it may be asked again. Nothing yet means at the first chance.
    next: Option<Instant>,
    /// Leftover setup files are removed once, a minute after the start.
    cleaned: bool,
}

impl App {
    /// Once a minute, so the first look is a minute after the start, and the
    /// next one comes with a new day.
    pub(super) fn look_for_updates(&mut self) -> Result<()> {
        // The dock has no card to trigger a check for plugin updates.
        store::due(self.config.plugin_news, self.config.plugin_auto);
        // A download in progress still needs the folder. Otherwise the first
        // minute is late enough that the setup or installer is done with it,
        // including when the user has turned automatic updates off.
        if matches!(self.updates.state, Found::Loading(_)) {
            return Ok(());
        }
        if !self.updates.cleaned {
            update::clean();
            self.updates.cleaned = true;
        }
        if !self.config.updates {
            return Ok(());
        }
        let now = Instant::now();
        let new_day = self.updates.answered != Some(update::day(ai::now()));
        if new_day && self.updates.next.is_none_or(|at| now >= at) {
            self.updates.next = Some(now + HOUR);
            update::look();
        }
        self.mention()
    }

    /// Shows the card for a new version, once a day at most.
    fn mention(&mut self) -> Result<()> {
        let Found::Found(version) = self.updates.state else { return Ok(()) };
        // Nobody would see it, or they are in the middle of the settings.
        if self.unseen() || self.settings.is_some() || !update::due(version, ai::now()) {
            return Ok(());
        }
        self.alert(Kind::Update)
    }

    /// The card is on screen.
    pub(super) fn mentioned(&self) {
        if let Some(version) = self.updates.state.offers() {
            update::told(version, ai::now());
        }
    }

    pub(super) fn update_news(&mut self, news: News) -> Result<()> {
        match news {
            News::Newest(newest) => {
                let asked = self.updates.state == Found::Asking;
                if newest.is_some() {
                    self.updates.answered = Some(update::day(ai::now()));
                    // Nothing to wait for when the next day begins.
                    self.updates.next = Some(Instant::now());
                }
                self.update_state(self.updates.state.hear(newest, Version::own()))?;
                if asked {
                    // They are looking at the answer.
                    self.mentioned();
                    return Ok(());
                }
                self.mention()
            }
            News::Failed => {
                if let Found::Loading(version) = self.updates.state {
                    self.update_state(Found::Failed(version))?;
                    return self.alert(Kind::Update);
                }
                Ok(())
            }
            // The new one waits for this one to be gone.
            News::Installed => {
                os::quit();
                Ok(())
            }
        }
    }

    fn update_state(&mut self, state: Found) -> Result<()> {
        if state == self.updates.state {
            return Ok(());
        }
        self.updates.state = state;
        if let Some(view) = &mut self.views.update {
            view.set(&self.ui, state)?;
        } else if state.offers().is_some() {
            self.views.update = Some(UpdateView::new(&self.ui, &self.main, state, update::installed())?);
        }
        if self.state.view() == View::Expanded(Kind::Menu) && self.views.menu.as_ref().is_some_and(|m| m.page == Page::Main) {
            self.fill_menu(Page::Main, None)?;
        }
        self.fill_settings(Some(Page::General), None)?;
        self.shown = None;
        self.refresh()
    }

    /// The user clicked "Update", or what stands in its place.
    pub(super) fn update_now(&mut self) -> Result<()> {
        match self.updates.state {
            Found::Found(version) if update::installed() => {
                update::install(version);
                self.update_state(Found::Loading(version))
            }
            Found::Found(_) | Found::Failed(_) => {
                launch::web(update::PAGE);
                self.leave_update()
            }
            Found::Loading(_) | Found::Asking => Ok(()),
            _ => {
                update::look();
                self.update_state(Found::Asking)
            }
        }
    }

    /// Puts the card away. It comes back tomorrow.
    pub(super) fn leave_update(&mut self) -> Result<()> {
        if self.state.view() == View::Expanded(Kind::Update) { self.end_alert() } else { Ok(()) }
    }

    /// In the quick menu, only when there is something to get.
    pub(super) fn update_row(&self) -> Option<Row> {
        let version = self.updates.state.offers()?;
        Some(Row::new(&fill(tr("Update to {}"), &[("", &version)]), End::More, Pick::Update))
    }

    /// The version in the settings, with what is known about a newer one.
    pub(super) fn version_row(&self) -> Row {
        let check = tr("Check now");
        let named = |text: &'static str, v: Version| fill(tr(text), &[("", &v)]);
        let (note, button) = match self.updates.state {
            Found::Unknown => (String::new(), check),
            Found::Asking => (tr("Looking for a newer one").into(), ""),
            Found::Unreachable => (tr("GitHub did not answer. Try again later").into(), check),
            Found::Current => (tr("This is the newest").into(), check),
            Found::Found(v) => {
                (named("{} is available", v), tr(if update::installed() { "Update" } else { "Open page" }))
            }
            Found::Loading(v) => (named("Getting {}. The island opens again by itself", v), ""),
            Found::Failed(v) => (named("{} was not installed. Download it yourself", v), tr("Open page")),
        };
        let label = named("Version {}", Version::own());
        let mut row = Row::new(&label, End::Word(button), Pick::Update).note(note);
        row.pick = row.pick.filter(|_| !button.is_empty());
        row
    }
}
