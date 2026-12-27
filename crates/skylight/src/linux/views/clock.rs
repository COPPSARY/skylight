//! Local time as the desktop is set to show it.

use std::ffi::CString;
use std::sync::OnceLock;

fn twelve_hours() -> bool {
    static TWELVE: OnceLock<bool> = OnceLock::new();
    *TWELVE.get_or_init(|| {
        if crate::kde::session() {
            return crate::kde::twelve_hours();
        }
        let asked = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "clock-format"])
            .output();
        asked.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("12h"))
    })
}

/// The day a week begins on, counted from Sunday.
pub(super) fn first_day() -> usize {
    static FIRST: OnceLock<usize> = OnceLock::new();
    *FIRST.get_or_init(|| {
        // This program stays in the C locale, so the one of the user is asked for.
        let asked = std::process::Command::new("locale").args(["-k", "first_weekday", "week-1stday"]).output();
        // Monday where nothing tells, as in most of the world.
        asked.ok().and_then(|o| begins(&String::from_utf8_lossy(&o.stdout))).unwrap_or(1)
    })
}

/// The first day in what `locale` says: one date to count from, a Sunday or a
/// Monday, and which day from there on is the first.
fn begins(told: &str) -> Option<usize> {
    let value = |name: &str| {
        let line = told.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('='))?;
        Some(line.trim().trim_matches('"'))
    };
    let from = if value("week-1stday")? == "19971201" { 1 } else { 0 };
    let first: usize = value("first_weekday")?.parse().ok()?;
    (1..=7).contains(&first).then(|| (from + first - 1) % 7)
}

fn format(at: i64, shape: &str) -> String {
    let Ok(shape) = CString::new(shape) else { return String::new() };
    let (time, mut local) = (at as libc::time_t, unsafe { std::mem::zeroed::<libc::tm>() });
    let mut text = [0u8; 40];
    unsafe {
        if libc::localtime_r(&time, &mut local).is_null() {
            return String::new();
        }
        let len = libc::strftime(text.as_mut_ptr().cast(), text.len(), shape.as_ptr(), &local);
        String::from_utf8_lossy(&text[..len]).trim().into()
    }
}

fn local_parts(at: i64) -> (i32, i32, i32) {
    let (time, mut local) = (at as libc::time_t, unsafe { std::mem::zeroed::<libc::tm>() });
    unsafe {
        if libc::localtime_r(&time, &mut local).is_null() {
            return (0, 0, 0);
        }
    }
    (local.tm_mon + 1, local.tm_mday, local.tm_wday)
}

/// The local date, to tell one day from the next.
pub(super) fn day(at: i64) -> String {
    format(at, "%Y-%m-%d")
}

/// The local date and time, such as 2026-12-31 09:05.
pub(super) fn stamp(at: i64) -> String {
    format(at, "%Y-%m-%d %H:%M")
}

/// The weekday and the day of the month.
pub(super) fn date(at: i64) -> String {
    let lang = crate::i18n::current();
    if lang.has_custom_date() {
        let (month, day, wday) = local_parts(at);
        if let Some(custom) = crate::i18n::format_date(lang, wday as usize, day as u32, month as u32) {
            return custom;
        }
    }
    format(at, "%a %-d")
}

/// Local clock time, with the weekday when it is not soon.
pub(super) fn moment(at: i64, now: i64) -> String {
    let lang = crate::i18n::current();
    let time = format(at, if twelve_hours() { "%l:%M %p" } else { "%H:%M" });
    // strftime runs in the C locale here, so let the language file localize AM/PM and weekdays.
    let time = crate::i18n::apply_meridiem(lang, &time);
    if at - now < 20 * 3600 {
        return time;
    }
    if let Some(custom) = crate::i18n::format_moment(lang, local_parts(at).2 as usize, &time) {
        return custom;
    }
    format!("{} {time}", format(at, "%a"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_day_is_read_from_the_locale() {
        // The United States, Germany, and one that counts from a Monday.
        assert_eq!(begins("first_weekday=1\nweek-1stday=19971130\n"), Some(0));
        assert_eq!(begins("first_weekday=2\nweek-1stday=19971130\n"), Some(1));
        assert_eq!(begins("first_weekday=1\nweek-1stday=19971201\n"), Some(1));
        assert_eq!(begins("first_weekday=7\nweek-1stday=19971130\n"), Some(6));
        for odd in ["", "first_weekday=2\n", "first_weekday=0\nweek-1stday=19971130", "first_weekday=x\nweek-1stday=19971130"] {
            assert_eq!(begins(odd), None, "{odd}");
        }
    }

    #[test]
    fn locale_answers_as_expected() {
        let asked = std::process::Command::new("locale").args(["-k", "first_weekday", "week-1stday"]).env("LC_ALL", "C").output();
        // Not every system has it.
        if let Ok(told) = asked.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()) {
            assert!(told.is_empty() || begins(&told) == Some(0), "{told}");
        }
    }
}
