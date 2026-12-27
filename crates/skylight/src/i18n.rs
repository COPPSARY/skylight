//! Interface language. English words at each call site are the keys; every
//! language lives in one `lang/<code>.txt` file embedded at build time, and
//! anything missing falls back to English.

use std::borrow::Cow;
use std::fmt::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

/// One embedded language, generated from `crates/skylight/lang/*.txt` by `build.rs`.
#[derive(Debug)]
pub struct Language {
    pub code: &'static str,
    #[allow(dead_code)]
    pub name: &'static str,
    pub menu_name: &'static str,
    pub aliases: &'static [&'static str],
    pub settings_code: &'static str,
    pub locales: &'static [&'static str],
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub text_locale: &'static str,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub time_locale: &'static str,
    pub weekdays: [&'static str; 7],
    pub has_weekdays: bool,
    pub date_format: &'static str,
    pub date_order: &'static str,
    pub moment_format: &'static str,
    pub am_format: &'static str,
    pub pm_format: &'static str,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub meridiem_first: bool,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub meridiem_space: bool,
    pub english_contexts: &'static [&'static str],
    pub strings: &'static [(&'static str, &'static str)],
    pub context: &'static [(&'static str, &'static str, &'static str)],
}

impl Language {
    pub fn lookup(&self, s: &str) -> Option<&'static str> {
        self.strings.binary_search_by(|&(k, _)| k.cmp(s)).ok().map(|i| self.strings[i].1)
    }

    pub fn lookup_ctx(&self, ctx: &str, s: &str) -> Option<&'static str> {
        self.context
            .binary_search_by(|&(c, k, _)| (c, k).cmp(&(ctx, s)))
            .ok()
            .map(|i| self.context[i].2)
    }

    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn is_base(&self) -> bool {
        self.code == "en"
    }

    pub fn weekday(&self, sun0: usize) -> Option<&'static str> {
        self.has_weekdays.then(|| self.weekdays.get(sun0).copied()).flatten()
    }

    pub fn effective_date_format(&self) -> &'static str {
        if !self.date_format.is_empty() {
            return self.date_format;
        }
        match self.date_order {
            "month-day" => "{month}/{day}",
            "day-month" => "{day}/{month}",
            "weekday-day" if self.has_weekdays => "{weekday} {day}",
            "day-weekday" if self.has_weekdays => "{day} {weekday}",
            _ => "",
        }
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub fn has_custom_date(&self) -> bool {
        !self.effective_date_format().is_empty()
    }

    fn matches_code(&self, code: &str) -> bool {
        self.code.eq_ignore_ascii_case(code) || self.aliases.iter().any(|a| a.eq_ignore_ascii_case(code))
    }

    fn saved_code(&self) -> &'static str {
        if self.settings_code.is_empty() { self.code } else { self.settings_code }
    }
}

include!(concat!(env!("OUT_DIR"), "/languages.rs"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    /// Picks the language matching the desktop locale, else English.
    System,
    /// A specific embedded language by its canonical BCP-47 `code`.
    Code(&'static str),
}

impl Default for Lang {
    fn default() -> Self {
        Self::Code("en")
    }
}

impl Lang {
    /// `System` followed by every embedded language, for the settings dropdown.
    pub fn all() -> Vec<Self> {
        std::iter::once(Self::System)
            .chain(LANGUAGES.iter().map(|l| Self::Code(l.code)))
            .collect()
    }

    /// The name stored in `settings.txt` (uses `settings_code` when set for downgrade safety).
    pub fn code(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Code(code) => LANGUAGES.iter().find(|l| l.code == code).map_or(code, Language::saved_code),
        }
    }

    /// Resolves a canonical code or legacy alias (`english`, `chinese`, `khmer`, `turkish`).
    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("system") {
            return Self::System;
        }
        LANGUAGES
            .iter()
            .find(|l| l.matches_code(code))
            .map_or_else(Self::default, |l| Self::Code(l.code))
    }

    /// Display name for the settings dropdown (uses `menu_name` when defined).
    pub fn label(self) -> &'static str {
        match self {
            Self::System => tr("System"),
            Self::Code(code) => LANGUAGES.iter().find(|l| l.code == code).map_or(code, |l| l.menu_name),
        }
    }

    fn resolve(self) -> usize {
        match self {
            Self::System => system_locale().map_or(0, |l| pick_locale(&l)),
            Self::Code(code) => LANGUAGES.iter().position(|l| l.code == code).unwrap_or(0),
        }
    }
}

/// True for `"system"`, any embedded language code, or any legacy alias.
pub fn valid_code(code: &str) -> bool {
    code.eq_ignore_ascii_case("system") || LANGUAGES.iter().any(|l| l.matches_code(code))
}

/// Index into `LANGUAGES` for the active language (`0` is English).
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

pub fn set(lang: Lang) {
    ACTIVE.store(lang.resolve(), Ordering::Relaxed);
}

pub fn current() -> &'static Language {
    &LANGUAGES[ACTIVE.load(Ordering::Relaxed).min(LANGUAGES.len() - 1)]
}

/// What the hook puts before a command that runs without a sandbox.
pub const SANDBOX: &str = "Outside the sandbox:\n";

/// The hook's sandbox notice prefix, localized only where it is drawn.
pub fn sandbox_text(s: &str) -> Cow<'_, str> {
    if let Some(rest) = s.strip_prefix(SANDBOX) {
        if let Some(localized) = current().lookup(SANDBOX) {
            return Cow::Owned(format!("{localized}{rest}"));
        }
    }
    Cow::Borrowed(s)
}

/// The translation for `s` in the active language, or `s` itself when missing.
pub fn tr(s: &str) -> &str {
    current().lookup(s).unwrap_or(s)
}

/// Like `tr`, for the few English words that mean different things in two places.
pub fn tr_ctx<'a>(s: &'a str, ctx: &str) -> &'a str {
    let lang = current();
    if lang.english_contexts.contains(&ctx) {
        return s;
    }
    lang.lookup_ctx(ctx, s).or_else(|| lang.lookup(s)).unwrap_or(s)
}

/// Fills `{}` positional and `{name}` named placeholders in a localized template.
/// Unknown placeholders are left as they are.
pub fn fill(template: &str, args: &[(&str, &dyn fmt::Display)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    let mut pos = 0;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let key = &after[..close];
        let found = if key.is_empty() {
            let v = args.iter().filter(|(name, _)| name.is_empty()).nth(pos);
            pos += 1;
            v
        } else {
            args.iter().find(|(name, _)| *name == key)
        };
        match found {
            Some((_, value)) => {
                let _ = write!(out, "{value}");
            }
            None => {
                out.push('{');
                out.push_str(key);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Formats a short date using the language's own template and weekday names, if set.
pub fn format_date(lang: &Language, wday_sun0: usize, day: u32, month: u32) -> Option<String> {
    let template = lang.effective_date_format();
    if template.is_empty() {
        return None;
    }
    if template.contains("{weekday}") && !lang.has_weekdays {
        return None;
    }
    let weekday = lang.weekday(wday_sun0).unwrap_or("");
    Some(fill(template, &[("weekday", &weekday), ("day", &day), ("month", &month)]))
}

/// Applies the language's `am_format` / `pm_format` when `time` ends with ` AM` or ` PM`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn apply_meridiem(lang: &Language, time: &str) -> String {
    if !lang.am_format.is_empty() {
        if let Some(rest) = time.strip_suffix(" AM") {
            return fill(lang.am_format, &[("time", &rest)]);
        }
    }
    if !lang.pm_format.is_empty() {
        if let Some(rest) = time.strip_suffix(" PM") {
            return fill(lang.pm_format, &[("time", &rest)]);
        }
    }
    time.to_string()
}

/// Formats a far-off moment (`weekday` + `time`) when the language defines weekdays.
pub fn format_moment(lang: &Language, wday_sun0: usize, time: &str) -> Option<String> {
    let weekday = lang.weekday(wday_sun0)?;
    let template = if lang.moment_format.is_empty() { "{weekday} {time}" } else { lang.moment_format };
    Some(fill(template, &[("weekday", &weekday), ("time", &time)]))
}

/// True when an `NSDateFormatter` short-time pattern uses a 24-hour clock.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn is_24_hour_pattern(pattern: &str) -> bool {
    pattern.contains(['H', 'k'])
}

/// Picks the explicit macOS `NSDateFormatter` time pattern respecting the user's 12/24-hour setting.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mac_time_shape(pattern: &str, meridiem_first: bool, meridiem_space: bool) -> &'static str {
    if is_24_hour_pattern(pattern) {
        "HH:mm"
    } else if meridiem_first && meridiem_space {
        "a h:mm"
    } else if meridiem_first {
        "ah:mm"
    } else {
        "h:mm a"
    }
}

/// Picks the explicit Windows `GetTimeFormatEx` pattern respecting the user's 12/24-hour setting.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn win_time_shape(twelve_hours: bool, meridiem_first: bool, meridiem_space: bool) -> &'static str {
    if !twelve_hours {
        "HH:mm"
    } else if meridiem_first && meridiem_space {
        "tt h:mm"
    } else if meridiem_first {
        "tth:mm"
    } else {
        "h:mm tt"
    }
}

/// Converts a BCP-47 tag such as `zh-cn` to an `NSLocale` identifier such as `zh_CN`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn ns_locale(tag: &str) -> String {
    let mut parts = tag.split(['-', '_']);
    let Some(first) = parts.next() else { return String::new() };
    let mut out = first.to_ascii_lowercase();
    for part in parts {
        out.push('_');
        if part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            out.push_str(&part.to_ascii_uppercase());
        } else if part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            let mut chars = part.chars();
            if let Some(c) = chars.next() {
                out.push(c.to_ascii_uppercase());
                out.extend(chars.map(|c| c.to_ascii_lowercase()));
            }
        } else {
            out.push_str(&part.to_ascii_uppercase());
        }
    }
    out
}

fn normalize_locale(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace('_', "-")
}

fn locale_matches(locale: &str, pattern: &str) -> bool {
    let l = normalize_locale(locale);
    let p = normalize_locale(pattern);
    if p.is_empty() {
        return false;
    }
    let Some(rest) = l.strip_prefix(&p) else { return false };
    rest.is_empty() || matches!(rest.as_bytes()[0], b'-' | b'.' | b'@')
}

/// Chooses the language with the longest matching locale prefix, falling back to English (`0`).
fn pick_locale(locale: &str) -> usize {
    pick_locale_in(LANGUAGES, locale)
}

fn pick_locale_in(langs: &[Language], locale: &str) -> usize {
    let mut best: Option<(usize, usize)> = None;
    for (i, lang) in langs.iter().enumerate() {
        for pattern in lang.locales {
            if locale_matches(locale, pattern) {
                let len = normalize_locale(pattern).len();
                if best.is_none_or(|(_, best_len)| len > best_len) {
                    best = Some((i, len));
                }
            }
        }
    }
    best.map_or(0, |(i, _)| i)
}

/// The first of the display languages. The user's locale follows the region
/// the formats are set to, which may be another.
#[cfg(windows)]
fn system_locale() -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut size) = (0, 0);
    // With nowhere to write, it only says how long the list is.
    unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut size) }.ok()?;
    let mut list = vec![0u16; size as usize];
    let room = Some(PWSTR(list.as_mut_ptr()));
    unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, room, &mut size) }.ok()?;
    // Names one after another, each ended by a zero.
    let first = list.split(|&c| c == 0).next()?;
    (!first.is_empty()).then(|| String::from_utf16_lossy(first))
}

/// The first of the preferred languages. The current locale follows the region,
/// so a Mac in Chinese set to another country would not count.
#[cfg(target_os = "macos")]
fn system_locale() -> Option<String> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;
    unsafe {
        let all: Retained<AnyObject> = msg_send![class!(NSLocale), preferredLanguages];
        let first: Option<Retained<NSString>> = msg_send![&*all, firstObject];
        first.map(|l| l.to_string())
    }
}

#[cfg(target_os = "linux")]
fn system_locale() -> Option<String> {
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(name) {
            if !v.is_empty() && v != "C" && v != "POSIX" && !v.starts_with("C.") {
                return Some(v);
            }
        }
    }
    None
}

/// True when `s` is a known translated label (used by `settings/find.rs` tests).
#[cfg(test)]
pub fn known(s: &str) -> bool {
    LANGUAGES.iter().any(|l| l.lookup(s).is_some())
}

/// All Khmer words with their English ones (used by `linux/render/text.rs` tests).
#[cfg(all(test, target_os = "linux"))]
pub fn khmer_words() -> &'static [(&'static str, &'static str)] {
    LANGUAGES.iter().find(|l| l.code == "km").map_or(&[], |l| l.strings)
}

#[cfg(test)]
#[path = "lang_format.rs"]
mod lang_format;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    struct Coverage {
        plain_hit: usize,
        plain_total: usize,
        plain_missing: Vec<String>,
        ctx_hit: usize,
        ctx_total: usize,
        ctx_missing: Vec<(String, String)>,
        unused: Vec<String>,
    }

    fn coverage_for(
        lang: &Language,
        plain: &BTreeSet<String>,
        ctx: &BTreeSet<(String, String)>,
    ) -> Coverage {
        let mut plain_hit = 0usize;
        let mut plain_missing = Vec::new();
        for key in plain {
            if lang.lookup(key).is_some() {
                plain_hit += 1;
            } else {
                plain_missing.push(key.clone());
            }
        }
        let mut ctx_hit = 0usize;
        let mut ctx_missing = Vec::new();
        for (c, key) in ctx {
            if lang.english_contexts.contains(&c.as_str()) || lang.lookup_ctx(c, key).is_some() {
                ctx_hit += 1;
            } else {
                ctx_missing.push((c.clone(), key.clone()));
            }
        }
        let mut unused = Vec::new();
        for &(k, _) in lang.strings {
            if !plain.contains(k) {
                unused.push(k.to_string());
            }
        }
        for &(c, k, _) in lang.context {
            if !ctx.contains(&(c.to_string(), k.to_string())) {
                unused.push(format!("context.{c}|{k}"));
            }
        }
        Coverage {
            plain_hit,
            plain_total: plain.len(),
            plain_missing,
            ctx_hit,
            ctx_total: ctx.len(),
            ctx_missing,
            unused,
        }
    }

    fn lang(code: &str) -> &'static Language {
        LANGUAGES.iter().find(|l| l.code == code).unwrap_or_else(|| panic!("missing {code}"))
    }

    fn blank_language(code: &'static str) -> Language {
        Language {
            code,
            name: code,
            menu_name: code,
            aliases: &[],
            settings_code: "",
            locales: &[],
            text_locale: code,
            time_locale: code,
            weekdays: [""; 7],
            has_weekdays: false,
            date_format: "",
            date_order: "system",
            moment_format: "",
            am_format: "",
            pm_format: "",
            meridiem_first: false,
            meridiem_space: false,
            english_contexts: &[],
            strings: &[],
            context: &[],
        }
    }

    /// Collects literal `tr("...")` / `tr_ctx("...", "...")` call sites plus known
    /// table/constant-driven strings translated via variables.
    fn collect_call_sites() -> (BTreeSet<String>, BTreeSet<(String, String)>) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut plain = BTreeSet::new();
        let mut ctx = BTreeSet::new();
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                    let Ok(src) = fs::read_to_string(&path) else { continue };
                    scan_source(&src, &mut plain, &mut ctx);
                }
            }
        }
        for p in crate::theme::PRESETS {
            plain.insert(p.name.to_string());
        }
        for tab in [
            "Appearance", "Island", "Bar", "Alerts", "Music", "AI tools", "Calls",
            "Focus timer", "To-do", "Plugins", "Shortcuts", "General",
            "System", "Display", "Look", "Style", "Bar and pets", "Sound",
        ] {
            plain.insert(tab.to_string());
        }
        // Known dynamic strings passed to `tr(var)` or `sandbox_text()`.
        plain.insert("Outside the sandbox:\n".to_string());
        for s in [
            "Inter", "Ubuntu", "Noto Sans", "Serif", "Mono",
            "Segoe UI", "Bahnschrift", "Georgia", "Consolas",
            "Helvetica", "Avenir", "Menlo",
            "Start when you sign in", "Start with Windows", "Start at login",
            "Like the system", "Like Windows", "Like macOS",
            "Animations are switched off in the system settings",
            "Animations are switched off in Windows",
            "Reduce motion is on in macOS",
            "Best efficiency", "Balanced", "Better performance", "Best performance",
            "Its plugin.json has a mistake in it",
            "Not made for this system",
            "Its plugin.json names no command",
            "Its command is too long to show here",
        ] {
            plain.insert(s.to_string());
        }
        (plain, ctx)
    }

    fn scan_source(src: &str, plain: &mut BTreeSet<String>, ctx: &mut BTreeSet<(String, String)>) {
        let bytes = src.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if let Some(next) = skip_non_code(src, i) {
                i = next;
                continue;
            }
            if src[i..].starts_with("#[cfg(test)]") {
                i = skip_cfg_test_item(src, i);
                continue;
            }
            if src[i..].starts_with("tr_ctx(") {
                let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                if prev_ok {
                    let start = i + "tr_ctx(".len();
                    if let Some((s, j)) = read_any_str(src, skip_ws(src, start)) {
                        let k = skip_ws(src, j);
                        if src[k..].starts_with(',') {
                            if let Some((c, _)) = read_any_str(src, skip_ws(src, k + 1)) {
                                ctx.insert((c, s));
                            }
                        }
                    }
                    i = start;
                    continue;
                }
            }
            if src[i..].starts_with("tr(") {
                let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                if prev_ok {
                    let start = i + "tr(".len();
                    if let Some((s, _)) = read_any_str(src, skip_ws(src, start)) {
                        plain.insert(s);
                    }
                    i = start;
                    continue;
                }
            }
            i += 1;
            while i < bytes.len() && !src.is_char_boundary(i) {
                i += 1;
            }
        }
    }

    fn skip_non_code(src: &str, i: usize) -> Option<usize> {
        let bytes = src.as_bytes();
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j] != b'\n' {
                j += 1;
            }
            return Some(j);
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut j = i + 2;
            let mut depth = 1usize;
            while j + 1 < bytes.len() && depth > 0 {
                if bytes[j] == b'/' && bytes[j + 1] == b'*' {
                    depth += 1;
                    j += 2;
                } else if bytes[j] == b'*' && bytes[j + 1] == b'/' {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            return Some(j.min(bytes.len()));
        }
        if bytes[i] == b'\'' {
            if let Some(end) = skip_char_literal(src, i) {
                return Some(end);
            }
        }
        if let Some((_, next)) = read_any_str(src, i) {
            return Some(next);
        }
        None
    }

    fn skip_char_literal(src: &str, start: usize) -> Option<usize> {
        let mut chars = src[start + 1..].char_indices();
        let (_, first) = chars.next()?;
        if first == '\\' {
            let (_, esc) = chars.next()?;
            match esc {
                'u' => {
                    if chars.next()?.1 != '{' {
                        return None;
                    }
                    loop {
                        let (_, c) = chars.next()?;
                        if c == '}' {
                            break;
                        }
                    }
                }
                'x' => {
                    chars.next()?;
                    chars.next()?;
                }
                _ => {}
            }
            let (rel, close) = chars.next()?;
            return (close == '\'').then_some(start + 1 + rel + 1);
        }
        let (rel, close) = chars.next()?;
        (close == '\'').then_some(start + 1 + rel + 1)
    }

    fn skip_cfg_test_item(src: &str, start: usize) -> usize {
        let bytes = src.as_bytes();
        let mut i = start + "#[cfg(test)]".len();
        while i < bytes.len() {
            if let Some(next) = skip_non_code(src, i) {
                i = next;
                continue;
            }
            if bytes[i] == b'{' {
                let mut depth = 1usize;
                i += 1;
                while i < bytes.len() && depth > 0 {
                    if let Some(next) = skip_non_code(src, i) {
                        i = next;
                        continue;
                    }
                    if bytes[i] == b'{' {
                        depth += 1;
                    } else if bytes[i] == b'}' {
                        depth -= 1;
                    }
                    i += 1;
                    while i < bytes.len() && !src.is_char_boundary(i) {
                        i += 1;
                    }
                }
                return i;
            }
            if bytes[i] == b';' {
                return i + 1;
            }
            i += 1;
            while i < bytes.len() && !src.is_char_boundary(i) {
                i += 1;
            }
        }
        bytes.len()
    }

    fn read_any_str(src: &str, start: usize) -> Option<(String, usize)> {
        let rest = &src[start..];
        if rest.starts_with('"') {
            return read_rust_str(src, start);
        }
        if rest.starts_with("b\"") {
            return read_rust_str(src, start + 1);
        }
        let raw_start = if rest.starts_with("br") {
            start + 2
        } else if rest.starts_with('r') {
            start + 1
        } else {
            return None;
        };
        let bytes = src.as_bytes();
        let mut hashes = 0usize;
        let mut j = raw_start;
        while j < bytes.len() && bytes[j] == b'#' {
            hashes += 1;
            j += 1;
        }
        if bytes.get(j) != Some(&b'"') {
            return None;
        }
        let content_start = j + 1;
        j = content_start;
        while j < bytes.len() {
            if bytes[j] == b'"' && bytes[j + 1..].len() >= hashes && bytes[j + 1..j + 1 + hashes].iter().all(|&b| b == b'#') {
                return Some((src[content_start..j].to_string(), j + 1 + hashes));
            }
            j += 1;
        }
        None
    }

    fn skip_ws(src: &str, mut i: usize) -> usize {
        let bytes = src.as_bytes();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    }

    fn read_rust_str(src: &str, start: usize) -> Option<(String, usize)> {
        if !src[start..].starts_with('"') {
            return None;
        }
        let mut chars = src[start + 1..].char_indices();
        let mut out = String::new();
        while let Some((rel, ch)) = chars.next() {
            match ch {
                '"' => return Some((out, start + 1 + rel + 1)),
                '\\' => {
                    let (_, esc) = chars.next()?;
                    match esc {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        '0' => out.push('\0'),
                        '\'' => out.push('\''),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '\n' => {
                            while let Some((_, c)) = chars.clone().next() {
                                if c.is_ascii_whitespace() {
                                    chars.next();
                                } else {
                                    break;
                                }
                            }
                        }
                        'x' => {
                            let mut hex = String::with_capacity(2);
                            hex.push(chars.next()?.1);
                            hex.push(chars.next()?.1);
                            let byte = u8::from_str_radix(&hex, 16).ok()?;
                            out.push(byte as char);
                        }
                        'u' => {
                            let (_, brace) = chars.next()?;
                            if brace != '{' {
                                return None;
                            }
                            let mut hex = String::new();
                            for (_, h) in chars.by_ref() {
                                if h == '}' {
                                    break;
                                }
                                hex.push(h);
                            }
                            let code = u32::from_str_radix(&hex, 16).ok()?;
                            out.push(char::from_u32(code)?);
                        }
                        _ => return None,
                    }
                }
                other => out.push(other),
            }
        }
        None
    }

    #[test]
    fn locales_pick_their_language() {
        for zh in ["zh-CN", "zh-Hans", "zh_Hans", "zh_Hans_CN", "zh-Hans-CN", "zh-Hans-KH", "zh_CN.UTF-8", "zh_SG", "zh-CN@foo"] {
            assert_eq!(LANGUAGES[pick_locale(zh)].code, "zh-CN", "{zh}");
        }
        for own in ["tr", "tr-TR", "tr-CY", "tr_TR.UTF-8", "tr_TR@euro", "TR"] {
            assert_eq!(LANGUAGES[pick_locale(own)].code, "tr", "{own}");
        }
        for own in ["km", "km-KH", "km_KH.UTF-8", "KM"] {
            assert_eq!(LANGUAGES[pick_locale(own)].code, "km", "{own}");
        }
        for (expected, locales) in [
            ("hi", ["hi", "hi-IN", "hi_IN.UTF-8"]),
            ("mr", ["mr", "mr-IN", "mr_IN.UTF-8"]),
            ("gu", ["gu", "gu-IN", "gu_IN.UTF-8"]),
            ("kn", ["kn", "kn-IN", "kn_IN.UTF-8"]),
            ("ta", ["ta", "ta-IN", "ta_IN.UTF-8"]),
            ("te", ["te", "te-IN", "te_IN.UTF-8"]),
            ("el", ["el", "el-GR", "el_GR.UTF-8"]),
            ("ja", ["ja", "ja-JP", "ja_JP.UTF-8"]),
        ] {
            for own in locales {
                assert_eq!(LANGUAGES[pick_locale(own)].code, expected, "{own}");
            }
        }
        for other in ["en-US", "zh-TW", "zh-HK", "zh-Hant", "zh-Hant-CN", "fr-FR", ""] {
            assert_eq!(LANGUAGES[pick_locale(other)].code, "en", "{other}");
        }
    }

    #[test]
    fn locale_matching_normalizes_separators_and_suffixes() {
        let langs = [
            Language { locales: &["en"], ..blank_language("en") },
            Language { locales: &["fr"], ..blank_language("fr") },
            Language { locales: &["fr-ca"], ..blank_language("fr-CA") },
        ];
        assert_eq!(langs[pick_locale_in(&langs, "fr_CA.UTF-8")].code, "fr-CA");
        assert_eq!(langs[pick_locale_in(&langs, "fr_CA@euro")].code, "fr-CA");
        assert_eq!(langs[pick_locale_in(&langs, "fr_FR.UTF-8")].code, "fr");
        assert_eq!(langs[pick_locale_in(&langs, "eng")].code, "en");
        assert!(!locale_matches("frx-CA", "fr"));
        assert!(!locale_matches("zh-Hant-CN", "zh-hans"));
        assert!(!locale_matches("en-US", ""));
    }

    #[test]
    fn every_translation_keeps_its_placeholders() {
        assert_eq!(LANGUAGES[0].code, "en", "English must be the base language at index 0");
        for lang in LANGUAGES {
            assert!(
                lang.strings.windows(2).all(|w| w[0].0 < w[1].0),
                "{} strings must be sorted with no duplicates",
                lang.code
            );
            assert!(
                lang.context.windows(2).all(|w| (w[0].0, w[0].1) < (w[1].0, w[1].1)),
                "{} context entries must be sorted with no duplicates",
                lang.code
            );
            for &(en, tr_val) in lang.strings {
                assert!(!tr_val.trim().is_empty(), "[{}] {en}", lang.code);
                assert_eq!(lang_format::placeholders(en), lang_format::placeholders(tr_val), "[{}] {en} -> {tr_val}", lang.code);
                for p in lang_format::placeholders(en) {
                    assert!(!p.contains(':'), "format specs are preformatted, not in language files: {en}");
                }
            }
            for &(ctx, en, tr_val) in lang.context {
                assert!(!tr_val.trim().is_empty(), "[{}] {ctx}|{en}", lang.code);
                assert_eq!(lang_format::placeholders(en), lang_format::placeholders(tr_val), "[{}] {ctx}|{en} -> {tr_val}", lang.code);
            }
        }
    }

    #[test]
    fn every_language_has_the_same_words() {
        let zh = lang("zh-CN");
        for code in ["tr", "km"] {
            let own = lang(code);
            assert_eq!(zh.strings.len(), own.strings.len(), "{code}");
            for (z, o) in zh.strings.iter().zip(own.strings) {
                assert_eq!(z.0, o.0, "{code}");
            }
        }
    }

    #[test]
    fn fill_replaces_positional_and_named_values_once() {
        assert_eq!(fill("{n} of {all}", &[("n", &2), ("all", &"4")]), "2 of 4");
        assert_eq!(fill("{} · {}", &[("", &"A"), ("", &"B")]), "A · B");
        assert_eq!(fill("{tool} 需要 {0} 步", &[("0", &3), ("tool", &"X")]), "X 需要 3 步");
        assert_eq!(fill("no placeholders", &[]), "no placeholders");
        assert_eq!(fill("{kept} {x}", &[("x", &"1")]), "{kept} 1");
    }

    #[test]
    fn every_preset_tab_and_context_matches_upstream() {
        let zh = lang("zh-CN");
        let tr_lang = lang("tr");
        let km = lang("km");
        for p in crate::theme::PRESETS {
            assert!(zh.lookup(p.name).is_some(), "missing zh theme: {}", p.name);
            assert!(tr_lang.lookup(p.name).is_some(), "missing tr theme: {}", p.name);
            assert!(km.lookup(p.name).is_some(), "missing km theme: {}", p.name);
        }
        assert_eq!(zh.lookup_ctx("ai", "On"), Some("已开启"));
        assert_eq!(zh.lookup_ctx("ai", "Off"), Some("未开启"));
        assert_eq!(zh.lookup_ctx("theme", "On"), Some("使用中"));
        assert_eq!(zh.lookup_ctx("hide", "Always"), Some("常隐藏"));
        assert_eq!(zh.lookup_ctx("saver", "Off"), Some("已关闭"));
        assert_eq!(zh.lookup_ctx("discord", "General"), Some("常规"));
        assert_eq!(tr_lang.lookup_ctx("theme", "On"), Some("Kullanımda"));
        assert_eq!(km.lookup_ctx("theme", "On"), Some("កំពុងប្រើ"));
        assert!(tr_lang.english_contexts.contains(&"discord"));
        assert!(km.english_contexts.contains(&"discord"));
        assert_eq!(zh.lookup("Outside the sandbox:\n"), Some("在沙箱外执行：\n"));
        assert_eq!(tr_lang.lookup("Outside the sandbox:\n"), Some("Korumalı alanın dışında:\n"));
        assert_eq!(km.lookup("Outside the sandbox:\n"), Some("នៅក្រៅ sandbox៖\n"));
        assert_eq!(km.time_locale, "en-us");
        assert_eq!(km.text_locale, "km-kh");
        assert!(tr_lang.meridiem_first && tr_lang.meridiem_space);
        assert!(zh.meridiem_first && !zh.meridiem_space);
        assert!(known("Language"));
        #[cfg(target_os = "linux")]
        assert!(!khmer_words().is_empty());
    }

    #[test]
    fn missing_keys_fall_back_to_english() {
        let zh = lang("zh-CN");
        assert_eq!(zh.lookup("No such key exists").unwrap_or("No such key exists"), "No such key exists");
        assert_eq!(zh.lookup_ctx("missing_ctx", "Language").or_else(|| zh.lookup("Language")), zh.lookup("Language"));
        assert_eq!(lang("en").lookup("Language"), None);
    }

    #[test]
    fn language_names_round_trip_and_support_aliases() {
        assert_eq!(Lang::default(), Lang::Code("en"));
        assert_eq!(Lang::from_code("system"), Lang::System);
        assert_eq!(Lang::System.code(), "system");
        assert_eq!(Lang::from_code("en").code(), "english");
        assert_eq!(Lang::from_code("english"), Lang::Code("en"));
        assert_eq!(Lang::from_code("zh-CN").code(), "chinese");
        assert_eq!(Lang::from_code("chinese"), Lang::Code("zh-CN"));
        assert_eq!(Lang::from_code("tr").code(), "turkish");
        assert_eq!(Lang::from_code("turkish"), Lang::Code("tr"));
        assert_eq!(Lang::from_code("km").code(), "khmer");
        assert_eq!(Lang::from_code("khmer"), Lang::Code("km"));
        assert_eq!(Lang::from_code("other"), Lang::Code("en"));

        assert_eq!(Lang::Code("km").label(), "Khmer (ខ្មែរ)");
        assert_eq!(Lang::Code("tr").label(), "Turkish (Türkçe)");
        assert_eq!(Lang::Code("zh-CN").label(), "Chinese (简体中文)");
        assert_eq!(Lang::Code("en").label(), "English");

        for code in ["system", "en", "english", "zh-CN", "chinese", "tr", "turkish", "km", "khmer"] {
            assert!(valid_code(code), "{code}");
        }
        assert!(!valid_code("chi"));
        assert!(!valid_code("unknown"));

        let all = Lang::all();
        assert_eq!(all.len(), 1 + LANGUAGES.len());
        assert_eq!(all[0], Lang::System);
    }

    #[test]
    fn clock_helpers_preserve_all_language_formatting() {
        let zh = lang("zh-CN");
        let tr_lang = lang("tr");
        let km = lang("km");
        let en = lang("en");
        assert_eq!(format_date(zh, 0, 25, 12).as_deref(), Some("周日 25日"));
        assert_eq!(format_date(tr_lang, 0, 25, 12).as_deref(), Some("25 Paz"));
        assert_eq!(format_date(km, 0, 25, 12).as_deref(), Some("អាទិត្យ 25"));
        assert_eq!(format_date(en, 0, 25, 12), None);
        assert_eq!(apply_meridiem(zh, "9:30 AM"), "上午9:30");
        assert_eq!(apply_meridiem(zh, "11:05 PM"), "下午11:05");
        assert_eq!(apply_meridiem(tr_lang, "9:30 AM"), "ÖÖ 9:30");
        assert_eq!(apply_meridiem(tr_lang, "11:05 PM"), "ÖS 11:05");
        assert_eq!(apply_meridiem(km, "9:30 AM"), "9:30 AM");
        assert_eq!(apply_meridiem(en, "9:30 AM"), "9:30 AM");
        assert_eq!(format_moment(zh, 1, "上午9:30").as_deref(), Some("周一 上午9:30"));
        assert_eq!(format_moment(tr_lang, 1, "ÖÖ 9:30").as_deref(), Some("Pzt ÖÖ 9:30"));
        assert_eq!(format_moment(km, 1, "9:30 AM").as_deref(), Some("ច័ន្ទ 9:30 AM"));
        assert_eq!(format_moment(en, 1, "9:30 AM"), None);
        assert_eq!(ns_locale("zh-cn"), "zh_CN");
        assert_eq!(ns_locale("tr-tr"), "tr_TR");
        assert_eq!(ns_locale("km-kh"), "km_KH");
        assert_eq!(ns_locale("zh-hans-hk"), "zh_Hans_HK");

        let md = Language { date_order: "month-day", ..blank_language("md") };
        let dm = Language { date_order: "day-month", ..blank_language("dm") };
        let wd_missing = Language { date_format: "{weekday} {day}", ..blank_language("wm") };
        assert_eq!(format_date(&md, 0, 25, 12).as_deref(), Some("12/25"));
        assert_eq!(format_date(&dm, 0, 25, 12).as_deref(), Some("25/12"));
        assert_eq!(format_date(&wd_missing, 0, 25, 12), None);

        assert!(is_24_hour_pattern("HH:mm"));
        assert!(is_24_hour_pattern("k:mm"));
        assert!(!is_24_hour_pattern("h:mm a"));
        assert_eq!(mac_time_shape("HH:mm", true, true), "HH:mm");
        assert_eq!(mac_time_shape("h:mm a", true, false), "ah:mm");
        assert_eq!(mac_time_shape("h:mm a", true, true), "a h:mm");
        assert_eq!(mac_time_shape("h:mm a", false, false), "h:mm a");
        assert_eq!(win_time_shape(false, true, true), "HH:mm");
        assert_eq!(win_time_shape(true, true, false), "tth:mm");
        assert_eq!(win_time_shape(true, true, true), "tt h:mm");
        assert_eq!(win_time_shape(true, false, false), "h:mm tt");
    }

    #[test]
    fn context_coverage_is_not_masked_by_plain_strings() {
        let l = Language { strings: &[("Off", "Éteint")], ..blank_language("fr") };
        let mut plain = BTreeSet::new();
        plain.insert("Off".to_string());
        let mut ctx = BTreeSet::new();
        ctx.insert(("ai".to_string(), "Off".to_string()));
        let cov = coverage_for(&l, &plain, &ctx);
        assert_eq!(cov.plain_hit, 1);
        assert_eq!(cov.ctx_hit, 0);
        assert_eq!(cov.ctx_missing, vec![("ai".to_string(), "Off".to_string())]);
    }

    #[test]
    fn scanner_handles_chars_raw_strings_nested_comments_and_inline_cfg_test() {
        let sample = r###"
fn before() {
    let q = '"';
    let _png = b"\x89PNG\r\n\x1a\n\0";
    let s = tr("After quote");
    let _life: &'static str = "x";
    let _raw = r#"not tr("Fake raw")"#;
    /* outer /* nested */ still comment tr("Fake nested") */
    let _r = tr(r#"Raw key"#);
}
#[cfg(test)]
fn helper() {
    let _x = tr("Skip helper");
}
fn after_helper() {
    let _y = tr("After helper");
    let _z = tr_ctx("On", "ai");
}
#[cfg(test)]
mod tests {
    fn t() {
        let _w = tr("Skip module");
    }
}
"###;
        let mut plain = BTreeSet::new();
        let mut ctx = BTreeSet::new();
        scan_source(sample, &mut plain, &mut ctx);
        assert!(plain.contains("After quote"));
        assert!(plain.contains("Raw key"));
        assert!(plain.contains("After helper"));
        assert!(ctx.contains(&("ai".to_string(), "On".to_string())));
        assert!(!plain.contains("Fake raw"));
        assert!(!plain.contains("Fake nested"));
        assert!(!plain.contains("Skip helper"));
        assert!(!plain.contains("Skip module"));
    }

    #[test]
    fn translation_coverage_report() {
        let (plain, ctx) = collect_call_sites();
        assert!(!plain.is_empty(), "expected to discover tr() call sites");
        assert!(!ctx.is_empty(), "expected to discover tr_ctx() call sites");
        for l in LANGUAGES.iter().filter(|l| !l.is_base()) {
            let cov = coverage_for(l, &plain, &ctx);
            let total = cov.plain_total + cov.ctx_total;
            let hit = cov.plain_hit + cov.ctx_hit;
            let pct = if total == 0 { 100.0 } else { hit as f64 * 100.0 / total as f64 };
            println!(
                "i18n coverage [{}]: {hit}/{total} ({pct:.1}%) [plain {}/{}, context {}/{}], {} unused",
                l.code, cov.plain_hit, cov.plain_total, cov.ctx_hit, cov.ctx_total, cov.unused.len()
            );
            for m in &cov.plain_missing {
                println!("  missing plain: {m}");
            }
            for (c, k) in &cov.ctx_missing {
                println!("  missing context: context.{c}|{k}");
            }
            for u in &cov.unused {
                println!("  unused: {u}");
            }
        }
    }

    #[test]
    fn parser_handles_quoting_context_and_rejects_bad_files() {
        let sample = "\u{feff}# comment\r\ncode = fr\r\nname = Français\r\nmenu_name = French (Français)\r\n\
            aliases = french\r\nlocales = fr\r\ntime_locale = en-us\r\n\
            weekdays = dim, lun, mar, mer, jeu, ven, sam\r\n\
            date_order = day-weekday\r\nmeridiem_first = yes\r\nmeridiem_space = yes\r\n\
            english_contexts = discord\r\n\
            [context.ai]\r\nOn = Activé\r\n\
            [strings]\r\n\" min\" = \" min\"\r\n\"A = B\\n\" = \"C = D\\n\"\r\n\"z\\u{200b}w\" = \"z\\u{200b}w\"\r\n";
        let parsed = lang_format::parse(sample, Some("fr")).unwrap();
        assert_eq!(parsed.code, "fr");
        assert_eq!(parsed.menu_name, "French (Français)");
        assert_eq!(parsed.text_locale, "fr");
        assert_eq!(parsed.time_locale, "en-us");
        assert!(parsed.meridiem_first && parsed.meridiem_space);
        assert_eq!(parsed.english_contexts, vec!["discord"]);
        assert!(parsed.strings.contains(&("z\u{200b}w".into(), "z\u{200b}w".into())));

        assert!(lang_format::parse(sample, Some("de")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\nweekdays = a, b\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\n[strings]\nA = 1\nA = 2\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\nnope = 1\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\ndate_format = {year}\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\ndate_format = {day}}\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\ndate_format = {{day}}\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\ntext_locale = fr fr\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\ntime_locale = en--US\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\ndate_format = {weekday} {day}\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\ndate_order = day-weekday\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\nmoment_format = {weekday} {time}\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\ndate_order = month-day\n", Some("fr")).is_ok());
        assert!(lang_format::parse("code = fr\nname = Fr\nsettings_code = nope\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\n[strings]\nHi {n} = Salut {m}\n", Some("fr")).is_err());
        assert!(lang_format::parse("code = fr\nname = Fr\n[strings]\n\"bad\\u{zz}\" = x\n", Some("fr")).is_err());

        let en = lang_format::parse("code = en\nname = English\naliases = english\nlocales = en\n", Some("en")).unwrap();
        let de = lang_format::parse("code = de\nname = Deutsch\nlocales = de\n", Some("de")).unwrap();
        let mut only_fr = vec![parsed.clone()];
        assert!(lang_format::validate_all(&mut only_fr).is_err());
        let mut dup = vec![en.clone(), parsed.clone(), parsed.clone()];
        assert!(lang_format::validate_all(&mut dup).is_err());
        let clash = lang_format::parse("code = xx\nname = Xx\naliases = english\n", Some("xx")).unwrap();
        let mut colliding = vec![en.clone(), clash];
        assert!(lang_format::validate_all(&mut colliding).is_err());
        let dup_loc = lang_format::parse("code = fr-CA\nname = Français (CA)\nlocales = fr_CA, fr\n", Some("fr-CA")).unwrap();
        let mut colliding_loc = vec![en.clone(), parsed.clone(), dup_loc];
        assert!(lang_format::validate_all(&mut colliding_loc).is_err());
        let mut ordered = vec![parsed, de, en];
        lang_format::validate_all(&mut ordered).unwrap();
        assert_eq!(ordered.iter().map(|l| l.code.as_str()).collect::<Vec<_>>(), vec!["en", "de", "fr"]);
    }
}
