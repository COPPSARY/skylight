use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};

/// Whether the user counts the hours to 12.
fn twelve_hours() -> bool {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_ITIME};
    let mut value = [0u16; 2];
    let len = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_ITIME, Some(&mut value)) };
    len > 0 && value[0] == u16::from(b'0')
}

/// The day a week begins on, counted from Sunday.
pub(super) fn first_day() -> usize {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK};
    let mut value = [0u16; 2];
    let len = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut value)) };
    // Windows counts from Monday.
    let from_monday = if len > 0 { value[0].saturating_sub(u16::from(b'0')) } else { 0 };
    (usize::from(from_monday) + 1) % 7
}

/// Unix seconds as local date and time.
fn local(at: i64) -> Option<SYSTEMTIME> {
    use windows::Win32::System::Time::*;
    let ticks = (at + 11_644_473_600) * 10_000_000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(local)
}

/// The local date, to tell one day from the next.
pub(super) fn day(at: i64) -> String {
    local(at).map_or(String::new(), |d| format!("{:04}-{:02}-{:02}", d.wYear, d.wMonth, d.wDay))
}

/// The local date and time, such as 2026-12-31 09:05.
pub(super) fn stamp(at: i64) -> String {
    local(at).map_or(String::new(), |d| format!("{:04}-{:02}-{:02} {:02}:{:02}", d.wYear, d.wMonth, d.wDay, d.wHour, d.wMinute))
}

/// The weekday and the day of the month.
pub(super) fn date(at: i64) -> String {
    use windows::Win32::Globalization::*;
    let Some(local) = local(at) else { return String::new() };
    let lang = crate::i18n::current();
    if let Some(custom) = crate::i18n::format_date(lang, local.wDayOfWeek as usize, local.wDay as u32, local.wMonth as u32) {
        return custom;
    }
    let locale_name = (!lang.is_base()).then(|| windows::core::HSTRING::from(lang.text_locale));
    let locale = locale_name
        .as_ref()
        .map_or(windows::core::PCWSTR::null(), |s| windows::core::PCWSTR(s.as_ptr()));
    let mut text = [0u16; 40];
    let len = unsafe {
        GetDateFormatEx(locale, ENUM_DATE_FORMATS_FLAGS(0), Some(&local), windows::core::w!("ddd d"), Some(&mut text), None)
    };
    String::from_utf16_lossy(&text[..(len.max(1) - 1) as usize])
}

/// Local clock time, with the weekday when it is not soon.
pub(super) fn moment(at: i64, now: i64) -> String {
    use windows::Win32::Globalization::*;
    let Some(local) = local(at) else { return String::new() };
    let mut text = [0u16; 40];
    let lang = crate::i18n::current();
    // Respect time_locale for GetTimeFormatEx (e.g. Khmer uses en-US so AM/PM stay Latin)
    // and text_locale for weekday formatting, keeping the OS 12/24h preference.
    let time_locale_name = (!lang.is_base()).then(|| windows::core::HSTRING::from(lang.time_locale));
    let time_locale = time_locale_name
        .as_ref()
        .map_or(windows::core::PCWSTR::null(), |s| windows::core::PCWSTR(s.as_ptr()));
    let text_locale_name = (!lang.is_base()).then(|| windows::core::HSTRING::from(lang.text_locale));
    let text_locale = text_locale_name
        .as_ref()
        .map_or(windows::core::PCWSTR::null(), |s| windows::core::PCWSTR(s.as_ptr()));
    let shape = if lang.is_base() {
        windows::core::PCWSTR::null()
    } else {
        match crate::i18n::win_time_shape(twelve_hours(), lang.meridiem_first, lang.meridiem_space) {
            "tt h:mm" => windows::core::w!("tt h:mm"),
            "tth:mm" => windows::core::w!("tth:mm"),
            "h:mm tt" => windows::core::w!("h:mm tt"),
            _ => windows::core::w!("HH:mm"),
        }
    };
    unsafe {
        let len = GetTimeFormatEx(time_locale, TIME_NOSECONDS, Some(&local), shape, Some(&mut text));
        let time = String::from_utf16_lossy(&text[..(len.max(1) - 1) as usize]);
        if at - now < 20 * 3600 {
            return time;
        }
        if let Some(custom) = crate::i18n::format_moment(lang, local.wDayOfWeek as usize, &time) {
            return custom;
        }
        let len = GetDateFormatEx(
            text_locale, ENUM_DATE_FORMATS_FLAGS(0), Some(&local), windows::core::w!("ddd"), Some(&mut text), None,
        );
        format!("{} {time}", String::from_utf16_lossy(&text[..(len.max(1) - 1) as usize]))
    }
}
