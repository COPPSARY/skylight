//! Notifications from apps the user picked. The system only sends change
//! events to packaged apps, so this looks every couple of seconds, and only
//! while at least one app is picked.

use crate::i18n::{fill, tr};
use super::media::Art;
use std::sync::{Arc, Condvar, Mutex};

#[cfg_attr(windows, path = "../windows/sources/notices.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/notices.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/notices.rs")]
mod sys;
#[cfg(windows)]
#[path = "../windows/sources/toast.rs"]
mod toast;

pub struct Notice {
    /// App id, for opening it.
    pub id: String,
    pub title: String,
    pub body: String,
    pub icon: Option<Art>,
    /// The icon is the photo of a person.
    pub round: bool,
}

/// In place of an app, for files that a phone sent.
pub const PHONE: &str = "skylight-phone";

/// The chat app that is offered by name.
pub const CHAT: &str = "Telegram";

/// True for a chat app, by its id or name. What people write there is not
/// shown, only who wrote.
pub fn chat(app: &str) -> bool {
    app.to_lowercase().contains("telegram")
}

/// What is shown of a chat message, from the lines of its notification: who
/// wrote and what, or the group, who wrote and what.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn message(lines: &[String]) -> Option<(String, String)> {
    let (title, rest) = lines.split_first()?;
    let body = match rest {
        [who, _] => fill(tr("{} sent a message"), &[("", &who.trim_end_matches(':'))]),
        // With one line it is not certain that it is a name.
        _ => tr("Sent a message").into(),
    };
    Some((title.clone(), body))
}

#[derive(Default)]
struct Shared {
    allowed: Vec<String>,
    /// Apps seen with a notification, to choose from.
    apps: Vec<String>,
    /// The chat app notifies in a way that can be read here.
    #[cfg_attr(not(windows), allow(dead_code))]
    heard: bool,
}

#[derive(Clone, Default)]
pub struct Notices(Arc<(Mutex<Shared>, Condvar)>);

impl Notices {
    pub fn allow(&self, apps: Vec<String>) {
        self.0 .0.lock().unwrap().allowed = apps;
        self.0 .1.notify_one();
    }

    /// Picked and recently seen apps, sorted, each with whether it is picked.
    pub fn choices(&self) -> Vec<(String, bool)> {
        choices(&self.0 .0.lock().unwrap())
    }

    /// True once the chat app has notified.
    pub fn heard(&self) -> bool {
        self.0 .0.lock().unwrap().heard
    }
}

fn choices(s: &Shared) -> Vec<(String, bool)> {
    let mut all: Vec<_> = s.allowed.iter().map(|a| (a.clone(), true)).collect();
    all.extend(s.apps.iter().filter(|a| !picked(&s.allowed, a)).map(|a| (a.clone(), false)));
    all.sort_by_key(|a| a.0.to_lowercase());
    all
}

/// The chat app counts as one, since its name depends on where it came from.
fn picked(allowed: &[String], app: &str) -> bool {
    allowed.iter().any(|a| a.to_lowercase() == app.to_lowercase() || (chat(a) && chat(app)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_says_who_but_not_what() {
        let says = |lines: &[&str]| message(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>());
        let is = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(says(&["Anna", "my secret"]), is("Anna", "Sent a message"));
        assert_eq!(says(&["Family", "Anna", "my secret"]), is("Family", "Anna sent a message"));
        assert_eq!(says(&["Anna"]), is("Anna", "Sent a message"));
        // Anything unusual shows less, not more.
        assert_eq!(says(&["Anna", "my", "secret", "x"]), is("Anna", "Sent a message"));
        assert_eq!(says(&[]), None);
        assert!(chat("Telegram.TelegramDesktop") && chat("org.telegram.desktop") && !chat("Mail"));
    }

    #[test]
    fn choices_are_sorted_and_not_doubled() {
        let s = Shared { allowed: vec!["mail".into()], apps: vec!["Zed".into(), "Mail".into(), "Chat".into()], ..Default::default() };
        let got = choices(&s);
        let want = [("Chat", false), ("mail", true), ("Zed", false)];
        assert_eq!(got, want.map(|(a, p)| (a.to_string(), p)));
        // The one from the store has another name.
        let s = Shared { allowed: vec!["Telegram Desktop".into()], apps: vec![CHAT.into()], ..Default::default() };
        assert_eq!(choices(&s), [("Telegram Desktop".to_string(), true)]);
        assert!(!picked(&["Mail".into()], CHAT));
    }
}
