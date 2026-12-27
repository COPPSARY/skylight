//! The system only sends change events to packaged apps, so this looks every
//! couple of seconds, and only while at least one app is picked.

use super::{chat, message, picked, toast, Notice, Notices, CHAT};
use crate::sources::media::decode;
use crate::sources::{apps, post, Event};
use std::collections::HashSet;
use std::time::Duration;
use windows::core::Result;
use windows::ApplicationModel::AppInfo;
use windows::Foundation::Size;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::UI::Notifications::Management::UserNotificationListener;
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

/// The chat app is offered before it ever sent anything, if it is installed.
/// This is its id and the kind of link it opens.
const KNOWN: (&str, &str) = ("Telegram.TelegramDesktop", "tg");
/// The desktop apps of AI tools, by their ids. Offered in the same way, since
/// their chats tell nobody else when an answer is there.
const TOOLS: [&str; 2] = ["Claude_pzs8sxrjxfjjc!Claude", "OpenAI.Codex_2p2nqsd0c76g0!App"];
const LOOK: Duration = Duration::from_secs(2);
/// With no app picked, only refresh the list offered in the menu.
const REST: Duration = Duration::from_secs(300);

impl Notices {
    /// `side` is the icon size to decode, in pixels.
    pub fn start(allowed: Vec<String>, side: u32) -> Self {
        let me = Self::default();
        me.allow(allowed);
        let shared = me.clone();
        // A copy from the store has to ask, and from the thread of the windows.
        let ask = crate::packaged()
            .then(|| UserNotificationListener::Current().and_then(|l| l.RequestAccessAsync()));
        crate::sources::work("notices", move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            if let Some(Ok(answer)) = ask {
                let _ = answer.join();
            }
            let _ = watch(&shared, side);
        });
        me
    }
}

fn watch(shared: &Notices, side: u32) -> Result<()> {
    let listener = UserNotificationListener::Current()?;
    if apps::opener(KNOWN.1).is_some() || apps::packages().iter().any(|p| chat(p)) {
        shared.0 .0.lock().unwrap().apps.push(CHAT.into());
    }
    shared.0 .0.lock().unwrap().apps.extend(TOOLS.iter().filter_map(|id| installed(id).ok()));
    let mut heard = apps::notified().iter().any(|a| chat(a));
    // Everything already waiting at the start is old news.
    let mut seen: Option<HashSet<u32>> = None;
    let mut changes = toast::Changes::default();
    loop {
        // First, so that it knows this state of the list the next time.
        if !changes.any() && seen.is_some() {
            // Nothing new.
        } else if let Ok(all) = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) {
            let mut now = HashSet::new();
            for n in &all {
                let Ok(id) = n.Id() else { continue };
                now.insert(id);
                if seen.as_ref().is_some_and(|s| s.contains(&id)) {
                    continue;
                }
                let Ok(app) = name(&n) else { continue };
                let wanted = {
                    let mut s = shared.0 .0.lock().unwrap();
                    heard |= chat(&app);
                    // Before the notice goes out, which is shown right away.
                    s.heard = heard;
                    if !s.apps.contains(&app) {
                        s.apps.push(app.clone());
                    }
                    picked(&s.allowed, &app)
                };
                if wanted && seen.is_some() {
                    if let Ok(notice) = read(&n, app, side) {
                        post(Event::Notice(Box::new(notice)));
                    }
                }
            }
            seen = Some(now);
            shared.0 .0.lock().unwrap().heard = heard;
        } else {
            // The user can keep all apps from reading them.
            shared.0 .0.lock().unwrap().heard = false;
        }
        let (lock, wake) = &*shared.0;
        let s = lock.lock().unwrap();
        let wait = if s.allowed.is_empty() { REST } else { LOOK };
        let (s, rest) = wake.wait_timeout(s, wait).unwrap();
        let was_resting = wait == REST && !rest.timed_out();
        drop(s);
        if was_resting {
            // Just switched on: skip what arrived while nobody was looking.
            seen = None;
        }
    }
}

/// Name of an app from the store, the same as its notifications carry. Fails if
/// this user does not have it.
fn installed(id: &str) -> Result<String> {
    Ok(AppInfo::GetFromAppUserModelId(&id.into())?.DisplayInfo()?.DisplayName()?.to_string_lossy())
}

fn name(n: &UserNotification) -> Result<String> {
    let info = n.AppInfo()?;
    if chat(&info.AppUserModelId()?.to_string_lossy()) {
        return Ok(CHAT.into());
    }
    Ok(info.DisplayInfo()?.DisplayName()?.to_string_lossy())
}

fn read(n: &UserNotification, app: String, side: u32) -> Result<Notice> {
    let info = n.AppInfo()?;
    let texts = n
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?
        .GetTextElements()?;
    let mut lines = vec![];
    for t in &texts {
        let line = t.Text()?.to_string_lossy();
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            lines.push(line);
        }
    }
    let id = info.AppUserModelId()?.to_string_lossy();
    let mut photo = None;
    if chat(&id) || chat(&app) {
        photo = toast::photo(n.Id()?, side);
        if let Some((title, body)) = message(&lines) {
            lines = vec![title, body];
        }
    }
    let title = if lines.is_empty() { app } else { lines.remove(0) };
    let size = Size { Width: side as f32, Height: side as f32 };
    let round = photo.is_some();
    let logo = || info.DisplayInfo()?.GetLogo(size).and_then(|l| decode(&l.into(), side));
    let own = || apps::icon(&apps::opener(KNOWN.1)?, side).filter(|_| id == KNOWN.0);
    let icon = photo.or_else(|| logo().ok()).or_else(own);
    Ok(Notice { id, title, body: lines.join(" \u{b7} "), icon, round })
}
