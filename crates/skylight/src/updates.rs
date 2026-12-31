//! Tells about newer versions of this app, and installs one when asked to.

use super::*;
use crate::i18n::{fill, tr};
use crate::sources::update::{self, News, State as Found, Version};
use crate::views::menu::{End, Pick, Row};
use crate::views::update::UpdateView;

/// Between questions while GitHub answers.
const EVERY: i64 = 4 * 3600;
/// Between tries while there is no answer.
const RETRY: i64 = 3600;

/// True when the wait is over. One longer than any that was set means that the
/// clock was set back, which must not hold the question off.
fn ask(next: i64, now: i64) -> bool {
    now >= next || next - now > EVERY
}

#[derive(Default)]
pub(super) struct Updates {
    pub state: Found,
    /// When GitHub may be asked again, by the clock, which goes on while the
    /// computer sleeps. Zero means at the first chance.
    next: i64,
    /// Leftover setup files are removed once, a minute after the start.
    cleaned: bool,
}

impl App {
    /// Once a minute, so the first look is a minute after the start, and the
    /// next one four hours after an answer.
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
        let now = ai::now();
        if ask(self.updates.next, now) {
            self.updates.next = now + RETRY;
            update::look();
        }
        self.mention()
    }

    /// Shows the card for a new version, once a day at most.
    fn mention(&mut self) -> Result<()> {
        let Found::Found(version) = self.updates.state else { return Ok(()) };
        // Nobody would see it, or they are in the middle of the settings. A dark
        // or locked screen counts too: a Mac wakes now and then with its lid
        // shut, and that would use up the day's mention.
        if self.still() || self.settings.is_some() || !update::due(version, ai::now()) {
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
                    self.updates.next = ai::now() + EVERY;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_is_asked_again_when_the_wait_is_over() {
        let now = 1_000_000;
        assert!(ask(0, now) && ask(now, now));
        assert!(!ask(now + 1, now) && !ask(now + EVERY, now));
        // The clock was set back.
        assert!(ask(now + EVERY + 1, now));
    }
}
