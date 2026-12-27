//! Local time as the Mac is set to show it.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;

fn locale_for(tag: &str) -> Retained<AnyObject> {
    let id = crate::i18n::ns_locale(tag);
    unsafe { msg_send![class!(NSLocale), localeWithLocaleIdentifier: &*NSString::from_str(&id)] }
}

/// Returns `(month, day, weekday_sun0)` in the local time zone using a fixed locale.
fn local_parts(at: i64) -> Option<(u32, u32, usize)> {
    unsafe {
        let date: Retained<AnyObject> = msg_send![class!(NSDate), dateWithTimeIntervalSince1970: at as f64];
        let format: Retained<AnyObject> = msg_send![class!(NSDateFormatter), new];
        let fixed: Retained<AnyObject> =
            msg_send![class!(NSLocale), localeWithLocaleIdentifier: &*NSString::from_str("en_US_POSIX")];
        let _: () = msg_send![&*format, setLocale: &*fixed];
        let _: () = msg_send![&*format, setDateFormat: &*NSString::from_str("M d EEE")];
        let text: Retained<NSString> = msg_send![&*format, stringFromDate: &*date];
        let s = text.to_string();
        let mut parts = s.split_whitespace();
        let month: u32 = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        let wday = match parts.next()? {
            "Sun" => 0,
            "Mon" => 1,
            "Tue" => 2,
            "Wed" => 3,
            "Thu" => 4,
            "Fri" => 5,
            "Sat" => 6,
            _ => return None,
        };
        Some((month, day, wday))
    }
}

fn localized_time(date: &AnyObject, tag: &str, meridiem_first: bool, meridiem_space: bool) -> String {
    unsafe {
        // How this Mac writes a short time says whether it counts to 12 or 24.
        let own: Retained<AnyObject> = msg_send![class!(NSDateFormatter), new];
        let _: () = msg_send![&*own, setTimeStyle: 1usize];
        let pattern: Retained<NSString> = msg_send![&*own, dateFormat];
        let shape = crate::i18n::mac_time_shape(&pattern.to_string(), meridiem_first, meridiem_space);
        let format: Retained<AnyObject> = msg_send![class!(NSDateFormatter), new];
        let loc = locale_for(tag);
        let _: () = msg_send![&*format, setLocale: &*loc];
        let _: () = msg_send![&*format, setDateFormat: &*NSString::from_str(shape)];
        let time: Retained<NSString> = msg_send![&*format, stringFromDate: date];
        time.to_string()
    }
}

/// The day a week begins on, counted from Sunday.
pub(super) fn first_day() -> usize {
    let first: usize = unsafe {
        let calendar: Retained<AnyObject> = msg_send![class!(NSCalendar), currentCalendar];
        msg_send![&*calendar, firstWeekday]
    };
    // A Mac counts from 1.
    first.saturating_sub(1) % 7
}

/// The local date, to tell one day from the next.
pub(super) fn day(at: i64) -> String {
    fixed(at, "yyyy-MM-dd")
}

/// The local date and time, such as 2026-12-31 09:05.
pub(super) fn stamp(at: i64) -> String {
    fixed(at, "yyyy-MM-dd HH:mm")
}

/// Local time in a shape that is the same on every Mac.
fn fixed(at: i64, shape: &str) -> String {
    unsafe {
        let date: Retained<AnyObject> = msg_send![class!(NSDate), dateWithTimeIntervalSince1970: at as f64];
        let format: Retained<AnyObject> = msg_send![class!(NSDateFormatter), new];
        // Else the year follows the calendar the Mac is set to.
        let fixed: Retained<AnyObject> =
            msg_send![class!(NSLocale), localeWithLocaleIdentifier: &*NSString::from_str("en_US_POSIX")];
        let _: () = msg_send![&*format, setLocale: &*fixed];
        let _: () = msg_send![&*format, setDateFormat: &*NSString::from_str(shape)];
        let text: Retained<NSString> = msg_send![&*format, stringFromDate: &*date];
        text.to_string()
    }
}

/// The weekday and the day of the month.
pub(super) fn date(at: i64) -> String {
    let lang = crate::i18n::current();
    if lang.has_custom_date() {
        if let Some((month, day, wday)) = local_parts(at) {
            if let Some(custom) = crate::i18n::format_date(lang, wday, day, month) {
                return custom;
            }
        }
    }
    unsafe {
        let date: Retained<AnyObject> = msg_send![class!(NSDate), dateWithTimeIntervalSince1970: at as f64];
        let format: Retained<AnyObject> = msg_send![class!(NSDateFormatter), new];
        if !lang.is_base() {
            let loc = locale_for(lang.text_locale);
            let _: () = msg_send![&*format, setLocale: &*loc];
        }
        let _: () = msg_send![&*format, setLocalizedDateFormatFromTemplate: &*NSString::from_str("EEEd")];
        let text: Retained<NSString> = msg_send![&*format, stringFromDate: &*date];
        text.to_string()
    }
}

/// Local clock time, with the weekday when it is not soon.
pub(super) fn moment(at: i64, now: i64) -> String {
    let lang = crate::i18n::current();
    unsafe {
        let date: Retained<AnyObject> = msg_send![class!(NSDate), dateWithTimeIntervalSince1970: at as f64];
        // No date and a short time, in the user's own hour style.
        let time: String = if lang.is_base() {
            let s: Retained<NSString> =
                msg_send![class!(NSDateFormatter), localizedStringFromDate: &*date, dateStyle: 0usize, timeStyle: 1usize];
            s.to_string()
        } else {
            localized_time(&date, lang.text_locale, lang.meridiem_first, lang.meridiem_space)
        };
        if at - now < 20 * 3600 {
            return time;
        }
        if let Some((_, _, wday)) = local_parts(at) {
            if let Some(custom) = crate::i18n::format_moment(lang, wday, &time) {
                return custom;
            }
        }
        let format: Retained<AnyObject> = msg_send![class!(NSDateFormatter), new];
        if !lang.is_base() {
            let loc = locale_for(lang.text_locale);
            let _: () = msg_send![&*format, setLocale: &*loc];
        }
        let _: () = msg_send![&*format, setLocalizedDateFormatFromTemplate: &*NSString::from_str("EEE")];
        let day: Retained<NSString> = msg_send![&*format, stringFromDate: &*date];
        format!("{day} {time}")
    }
}
