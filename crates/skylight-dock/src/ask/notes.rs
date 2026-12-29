//! What apps told lately, as Windows keeps it. It is only read when someone looks at
//! it, and stays in memory.

use serde_json::{json, Value};
use windows::core::Result;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

/// As many as anyone reads.
const MOST: usize = 40;

/// None if Windows does not let anyone read them.
pub fn read() -> Option<Vec<Value>> {
    #[cfg(debug_assertions)]
    if crate::stage::trying() {
        // A test never shows what is private.
        let all = std::env::var("DOCK_NOTES").ok().and_then(|n| serde_json::from_str(&n).ok());
        return Some(all.unwrap_or_default());
    }
    let listener = UserNotificationListener::Current().ok()?;
    if listener.GetAccessStatus().ok()? == UserNotificationListenerAccessStatus::Denied {
        return None;
    }
    let all = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64) + 11_644_473_600;
    let mut all: Vec<(i64, Value)> = (&all).into_iter().filter_map(|n| one(&n, now).ok()).collect();
    all.sort_by_key(|n| n.0);
    all.truncate(MOST);
    Some(all.into_iter().map(|n| n.1).collect())
}

fn one(n: &UserNotification, now: i64) -> Result<(i64, Value)> {
    let info = n.AppInfo()?;
    let texts = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?.GetTextElements()?;
    let mut lines: Vec<String> = (&texts).into_iter().filter_map(|t| Some(t.Text().ok()?.to_string_lossy()))
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()).collect();
    let from = info.DisplayInfo()?.DisplayName()?.to_string_lossy();
    let title = if lines.is_empty() { from.clone() } else { lines.remove(0) };
    let age = (now - n.CreationTime()?.universal_time / 10_000_000).max(0);
    Ok((age, json!({ "id": n.Id()?, "app": info.AppUserModelId()?.to_string_lossy(), "from": from, "title": title, "text": lines.join(" \u{b7} "), "age": age })))
}

/// Takes one away, or all of them.
pub fn drop(id: Option<u32>) {
    if cfg!(debug_assertions) && crate::stage::trying() {
        return;
    }
    let Ok(listener) = UserNotificationListener::Current() else { return };
    let _ = match id {
        Some(id) => listener.RemoveNotification(id),
        None => listener.ClearNotifications(),
    };
}
