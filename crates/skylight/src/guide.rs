//! Connecting the voice chat app, and the one for messages: how it is going,
//! what the user is told and the one thing to do next. The island and the
//! settings both ask here, so they always say the same.

use crate::i18n::{fill, tr};
use crate::sources::notices::CHAT;
use crate::sources::voice::{self, Trouble};
use crate::views::menu::Pick;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    // To an app of one's own for calls, for those the built-in one does not
    // let in.
    Make,
    Copy,
    Allow,
    Approve,
    // To messages on the island.
    Notify,
    Turn,
    Popup,
    Banner,
}

impl Step {
    pub const CALLS: [Self; 4] = [Self::Make, Self::Copy, Self::Allow, Self::Approve];
    pub const MESSAGES: [Self; 4] = [Self::Notify, Self::Turn, Self::Popup, Self::Banner];

    /// True for a step to messages, false for one to calls.
    pub fn messages(self) -> bool {
        Self::MESSAGES.contains(&self)
    }

    /// The guide this step is in.
    pub fn all(self) -> [Self; 4] {
        if self.messages() { Self::MESSAGES } else { Self::CALLS }
    }

    pub fn number(self) -> usize {
        self.all().iter().position(|s| *s == self).unwrap_or(0) + 1
    }

    pub fn before(self) -> Option<Self> {
        self.number().checked_sub(2).map(|i| self.all()[i])
    }
}

/// How connecting is going.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Offer,
    /// The question is on the screen of the chat app.
    Waiting,
    Trouble(Trouble),
    On,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub text: String,
    /// The thing to do now, rather than something quiet.
    pub main: bool,
    pub pick: Pick,
}

fn button(text: impl Into<String>, main: bool, pick: Pick) -> Button {
    Button { text: text.into(), main, pick }
}

impl Trouble {
    /// The step that puts it right. None if trying again is enough.
    pub fn step(&self) -> Option<Step> {
        match self {
            Self::NotLetIn => Some(Step::Make),
            Self::WrongId => Some(Step::Copy),
            Self::Redirect | Self::NotPublic => Some(Step::Allow),
            _ => None,
        }
    }

    /// In a few words, for the island.
    fn short(&self) -> String {
        let chat = voice::name();
        match self {
            Self::NotOpen => fill(tr("Open the {chat} app first"), &[("chat", &chat)]),
            Self::NotLetIn => fill(tr("{chat} needs a one-time setup"), &[("chat", &chat)]),
            Self::Cancelled => tr("You cancelled it").into(),
            Self::Offline => tr("No internet connection").into(),
            Self::WrongId => tr("That ID did not work").into(),
            Self::Redirect | Self::NotPublic => tr("One setting is missing").into(),
            Self::Expired => fill(tr("{chat} signed you out"), &[("chat", &chat)]),
            Self::Other(said) => fill(tr("{chat}: {said}"), &[("chat", &chat), ("said", &said)]),
        }
    }

    /// Above the step that puts it right.
    pub fn long(&self) -> String {
        let chat = voice::name();
        match self {
            Self::NotLetIn => fill(tr("{chat} did not let you in yet. These steps fix it, and you only do them once"), &[("chat", &chat)]),
            Self::WrongId => tr("That ID did not work. Copy it once more").into(),
            Self::Redirect => tr("The address is missing. Add it, then click Save Changes").into(),
            Self::NotPublic => tr("Public Client is still off. Turn it on, then click Save Changes").into(),
            _ => self.short(),
        }
    }
}

impl Stage {
    /// What to say, and the one button beside it.
    pub fn say(&self) -> (String, Button) {
        let chat = voice::name();
        match self {
            Self::Offer => (tr("See who is talking").into(), button(fill(tr("Connect {chat}"), &[("chat", &chat)]), true, Pick::Voice)),
            Self::Waiting => (fill(tr("Click Authorize in {chat}"), &[("chat", &chat)]), button(fill(tr("Show {chat}"), &[("chat", &chat)]), false, Pick::ShowChat)),
            Self::On => (tr("Connected").into(), button(tr("Disconnect"), false, Pick::Voice)),
            Self::Trouble(t) => (t.short(), match t.step() {
                Some(Step::Make) => button(tr("Set up"), true, Pick::Guide(Step::Make)),
                Some(step) => button(tr("Fix it"), true, Pick::Guide(step)),
                None => button(tr("Try again"), true, Pick::Voice),
            }),
        }
    }

    pub fn trouble(&self) -> Option<&Trouble> {
        if let Self::Trouble(t) = self { Some(t) } else { None }
    }
}

/// How the app for messages is doing: what to say, whether that is good, and
/// the button beside it. `heard` is true once the system got something from it.
pub fn messages(on: Option<String>, heard: bool) -> (&'static str, Option<bool>, Button) {
    let guided = cfg!(windows);
    match on {
        Some(app) if heard || !guided => (tr("Connected. Shows who wrote, never what they wrote"), Some(true), button(tr("Turn off"), false, Pick::App(app))),
        Some(_) => (tr("Turned on. Waiting for its first notification"), None, button(tr("Check the steps"), false, Pick::Guide(Step::Notify))),
        None if guided => (tr("Not connected. Can show who wrote to you"), None, button(tr("Set up"), true, Pick::Guide(Step::Notify))),
        None => (tr("Not connected. Can show who wrote to you"), None, button(tr("Turn on"), true, Pick::Messages)),
    }
}

/// One step as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub step: Step,
    pub title: String,
    pub text: String,
    pub warn: Option<String>,
    pub main: Button,
    pub other: Option<Button>,
}

/// `gone` is true once the website or the app of this step was opened.
pub fn shown(step: Step, gone: bool, stage: &Stage, warn: Option<String>) -> Shown {
    let chat = voice::name();
    let warn = warn.or(stage.trouble().filter(|t| !step.messages() && t.step().is_none_or(|s| s == step)).map(Trouble::long));
    let (title, text, main, other) = match step {
        Step::Make => (
            fill(tr("Make a {chat} app"), &[("chat", &chat)]),
            tr("Click New Application, type any name, tick the box, then click Create.").to_string(),
            if gone { button(tr("Next"), true, Pick::Guide(Step::Copy)) } else { button(fill(tr("Open {chat}'s website"), &[("chat", &chat)]), true, Pick::CreateApp) },
            Some(if gone { button(tr("Open the website again"), false, Pick::CreateApp) } else { button(tr("I already have one"), false, Pick::Guide(Step::Copy)) }),
        ),
        Step::Copy => (
            tr("Copy its ID").into(),
            tr("On the page of your new app, find Application ID and click Copy. Then come back here.").into(),
            button(tr("Paste the ID"), true, Pick::PasteApp),
            Some(button(tr("Open the website again"), false, Pick::Site)),
        ),
        Step::Allow => (
            tr("Change two settings").into(),
            tr("On OAuth2, turn on Public Client. Click Add Redirect, paste the address, then Save Changes.").into(),
            if gone { button(tr("I saved it"), true, Pick::Guide(Step::Approve)) } else { button(tr("Copy address and open page"), true, Pick::AppPage) },
            Some(if gone { button(tr("Copy address and open page again"), false, Pick::AppPage) } else { button(tr("I already did this"), false, Pick::Guide(Step::Approve)) }),
        ),
        Step::Approve => {
            let (_, mut main) = if *stage == Stage::Waiting { stage.say() } else { Stage::Offer.say() };
            // There is nothing quieter beside it here.
            main.main = true;
            (fill(tr("Connect {chat}"), &[("chat", &chat)]), fill(tr("{chat} asks if this is all right. Click Authorize there, and you are done."), &[("chat", &chat)]), main,
                stage.trouble().map(|_| button(tr("Still not let in? Add yourself under App Testers"), false, Pick::Site)))
        }
        Step::Notify => (
            fill(tr("Let {CHAT} notify Windows"), &[("CHAT", &CHAT)]),
            tr("In its settings, turn on \u{201c}Desktop notifications\u{201d} and \u{201c}Use Windows notifications\u{201d}.").into(),
            if gone { button(tr("Both are on"), true, Pick::Guide(Step::Turn)) } else { button(fill(tr("Open {CHAT}'s settings"), &[("CHAT", &CHAT)]), true, Pick::ChatSettings) },
            Some(if gone { button(tr("Open the settings again"), false, Pick::ChatSettings) } else { button(tr("Both are on already"), false, Pick::Guide(Step::Turn)) }),
        ),
        Step::Turn => (
            fill(tr("Turn {CHAT} on in Skylight"), &[("CHAT", &CHAT)]),
            tr("Skylight shows who wrote, never what they wrote. The switch is also under Alerts.").into(),
            button(fill(tr("Turn on {CHAT}"), &[("CHAT", &CHAT)]), true, Pick::Messages),
            None,
        ),
        Step::Popup => (
            fill(tr("Hide the {CHAT} pop-up"), &[("CHAT", &CHAT)]),
            tr("Or you see every message twice. This opens the notification settings of Windows.").into(),
            button(fill(tr("Hide the {CHAT} pop-up"), &[("CHAT", &CHAT)]), true, Pick::Popups),
            Some(button(tr("Keep the pop-up"), false, Pick::Unguide)),
        ),
        Step::Banner => (
            tr("Turn off the banner only").into(),
            fill(tr("Click {CHAT} there. Turn off “Show notification banners” and leave the other one on."), &[("CHAT", &CHAT)]),
            button(tr("Done"), true, Pick::Unguide),
            Some(button(tr("Open the settings of Windows again"), false, Pick::Popups)),
        ),
    };
    Shown { step, title, text, warn, main, other }
}

/// Lets a development build show how each trouble looks, as
/// `SKYLIGHT_TROUBLE=NotLetIn`.
pub fn pretended() -> Option<Trouble> {
    if !cfg!(debug_assertions) {
        return None;
    }
    Some(match std::env::var("SKYLIGHT_TROUBLE").ok()?.as_str() {
        "NotOpen" => Trouble::NotOpen,
        "NotLetIn" => Trouble::NotLetIn,
        "Cancelled" => Trouble::Cancelled,
        "Offline" => Trouble::Offline,
        "WrongId" => Trouble::WrongId,
        "Redirect" => Trouble::Redirect,
        "NotPublic" => Trouble::NotPublic,
        "Expired" => Trouble::Expired,
        said => Trouble::Other(said.into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_trouble_has_a_way_out() {
        let leads = |t: Trouble| Stage::Trouble(t).say().1;
        for (t, step) in [
            (Trouble::NotLetIn, Step::Make), (Trouble::WrongId, Step::Copy),
            (Trouble::Redirect, Step::Allow), (Trouble::NotPublic, Step::Allow),
        ] {
            assert_eq!(leads(t).pick, Pick::Guide(step));
        }
        // Nobody has to make an app for these.
        for t in [Trouble::NotOpen, Trouble::Cancelled, Trouble::Offline, Trouble::Expired, Trouble::Other("x".into())] {
            let b = leads(t);
            assert!(b.main && b.pick == Pick::Voice, "{}", b.text);
        }
    }

    #[test]
    fn a_step_has_one_main_button() {
        for step in Step::CALLS.into_iter().chain(Step::MESSAGES) {
            for gone in [false, true] {
                for stage in [Stage::Offer, Stage::Waiting, Stage::Trouble(Trouble::Cancelled)] {
                    let s = shown(step, gone, &stage, None);
                    assert!(s.main.main && !s.other.is_some_and(|b| b.main), "{step:?}");
                    // More would be cut off.
                    assert!(s.text.chars().count() <= 92, "{step:?}");
                }
            }
        }
    }

    #[test]
    fn a_warning_shows_only_where_it_helps() {
        let stage = Stage::Trouble(Trouble::NotPublic);
        assert!(shown(Step::Allow, false, &stage, None).warn.is_some());
        assert!(shown(Step::Make, false, &stage, None).warn.is_none());
        assert_eq!(Step::Make.before(), None);
        assert_eq!(Step::Approve.before(), Some(Step::Allow));
        // Trouble with calls says nothing about messages.
        assert!(Step::MESSAGES.iter().all(|s| shown(*s, false, &Stage::Trouble(Trouble::Offline), None).warn.is_none()));
        assert_eq!((Step::Notify.before(), Step::Notify.number()), (None, 1));
        assert_eq!((Step::Banner.before(), Step::Banner.number()), (Some(Step::Popup), 4));
    }

    #[test]
    fn messages_say_how_they_are_doing() {
        let on = || Some("Chat".to_string());
        assert_eq!(messages(on(), true).2.pick, Pick::App("Chat".into()));
        assert!(messages(on(), true).0.starts_with("Connected") && messages(None, true).0.starts_with("Not connected"));
        // Picked alone proves nothing where the app has a setting for it too.
        #[cfg(windows)]
        assert_eq!((messages(on(), false).1, messages(on(), false).2.pick), (None, Pick::Guide(Step::Notify)));
    }
}
