//! Parser and validator for embedded `lang/*.txt` language files.
//! Shared by `build.rs` and unit tests so nothing is compiled into the binary
//! unless tests are running.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLanguage {
    pub code: String,
    pub name: String,
    pub menu_name: String,
    pub aliases: Vec<String>,
    pub settings_code: String,
    pub locales: Vec<String>,
    pub text_locale: String,
    pub time_locale: String,
    pub weekdays: [String; 7],
    pub has_weekdays: bool,
    pub date_format: String,
    pub date_order: String,
    pub moment_format: String,
    pub am_format: String,
    pub pm_format: String,
    pub meridiem_first: bool,
    pub meridiem_space: bool,
    pub english_contexts: Vec<String>,
    pub strings: Vec<(String, String)>,
    pub context: Vec<(String, String, String)>,
}

/// Parses a single UTF-8 language file. When `expected_stem` is given, the
/// file's `code` must match it (for example `zh-CN.txt` must declare `code = zh-CN`).
pub fn parse(input: &str, expected_stem: Option<&str>) -> Result<ParsedLanguage, String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut meta: BTreeMap<String, String> = BTreeMap::new();
    let mut strings: BTreeMap<String, String> = BTreeMap::new();
    let mut context: BTreeMap<(String, String), String> = BTreeMap::new();

    #[derive(Clone, PartialEq, Eq)]
    enum Section {
        Meta,
        Strings,
        Context(String),
    }

    let mut section = Section::Meta;
    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let name = trimmed[1..trimmed.len() - 1].trim();
            section = if name == "strings" {
                Section::Strings
            } else if let Some(ctx) = name.strip_prefix("context.") {
                if ctx.is_empty() || !ctx.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
                    return Err(format!("line {line_no}: invalid context name '{ctx}'"));
                }
                Section::Context(ctx.to_string())
            } else {
                return Err(format!("line {line_no}: unknown section '[{name}]'"));
            };
            continue;
        }
        let (key, value) = split_entry(trimmed).map_err(|e| format!("line {line_no}: {e}"))?;
        match &section {
            Section::Meta => {
                if !matches!(
                    key.as_str(),
                    "code"
                        | "name"
                        | "menu_name"
                        | "aliases"
                        | "settings_code"
                        | "locales"
                        | "text_locale"
                        | "time_locale"
                        | "weekdays"
                        | "date_format"
                        | "date_order"
                        | "moment_format"
                        | "am_format"
                        | "pm_format"
                        | "meridiem_first"
                        | "meridiem_space"
                        | "english_contexts"
                ) {
                    return Err(format!("line {line_no}: unknown metadata key '{key}'"));
                }
                if meta.insert(key.clone(), value).is_some() {
                    return Err(format!("line {line_no}: duplicate metadata key '{key}'"));
                }
            }
            Section::Strings => {
                if key.is_empty() {
                    return Err(format!("line {line_no}: translation key cannot be empty"));
                }
                if value.trim().is_empty() {
                    return Err(format!("line {line_no}: translation value for '{key}' cannot be empty"));
                }
                if strings.insert(key.clone(), value).is_some() {
                    return Err(format!("line {line_no}: duplicate translation key '{key}'"));
                }
            }
            Section::Context(ctx) => {
                if key.is_empty() {
                    return Err(format!("line {line_no}: context translation key cannot be empty"));
                }
                if value.trim().is_empty() {
                    return Err(format!("line {line_no}: translation value for '{ctx}|{key}' cannot be empty"));
                }
                if context.insert((ctx.clone(), key.clone()), value).is_some() {
                    return Err(format!("line {line_no}: duplicate context key '{ctx}|{key}'"));
                }
            }
        }
    }

    let code = meta.remove("code").unwrap_or_default().trim().to_string();
    if code.is_empty() {
        return Err("missing required metadata key 'code'".into());
    }
    if !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(format!("invalid language code '{code}'"));
    }
    if code.eq_ignore_ascii_case("system") {
        return Err("language code cannot be 'system'".into());
    }
    if let Some(stem) = expected_stem {
        if code != stem {
            return Err(format!("language code '{code}' does not match filename stem '{stem}'"));
        }
    }

    let name = meta.remove("name").unwrap_or_default().trim().to_string();
    if name.is_empty() {
        return Err("missing required metadata key 'name'".into());
    }
    let menu_name = match meta.remove("menu_name") {
        Some(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => name.clone(),
    };

    let aliases = split_list(meta.remove("aliases").as_deref().unwrap_or(""), true)?;
    if aliases.iter().any(|a| a == "system") {
        return Err("language alias cannot be 'system'".into());
    }

    let settings_code = meta.remove("settings_code").unwrap_or_default().trim().to_string();
    if !settings_code.is_empty()
        && !settings_code.eq_ignore_ascii_case(&code)
        && !aliases.iter().any(|a| a.eq_ignore_ascii_case(&settings_code))
    {
        return Err(format!("settings_code '{settings_code}' must match 'code' or one of 'aliases'"));
    }

    let locales = split_list(meta.remove("locales").as_deref().unwrap_or(""), true)?;
    let text_locale = match meta.remove("text_locale") {
        Some(v) if !v.trim().is_empty() => v.trim().to_ascii_lowercase(),
        _ => code.to_ascii_lowercase(),
    };
    validate_locale_tag("text_locale", &text_locale)?;

    let time_locale = match meta.remove("time_locale") {
        Some(v) if !v.trim().is_empty() => v.trim().to_ascii_lowercase(),
        _ => text_locale.clone(),
    };
    validate_locale_tag("time_locale", &time_locale)?;

    let english_contexts = split_list(meta.remove("english_contexts").as_deref().unwrap_or(""), false)?;
    for ctx in &english_contexts {
        if !ctx.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return Err(format!("invalid context name '{ctx}' in english_contexts"));
        }
    }

    let raw_weekdays = meta.remove("weekdays").unwrap_or_default();
    let weekday_list = split_list(&raw_weekdays, false)?;
    let (has_weekdays, weekdays) = if weekday_list.is_empty() {
        (false, std::array::from_fn(|_| String::new()))
    } else if weekday_list.len() == 7 {
        let mut arr: [String; 7] = std::array::from_fn(|_| String::new());
        for (slot, w) in arr.iter_mut().zip(weekday_list) {
            *slot = w;
        }
        (true, arr)
    } else {
        return Err(format!("'weekdays' must be empty or have 7 comma-separated names (got {})", weekday_list.len()));
    };

    let date_order = meta.remove("date_order").unwrap_or_else(|| "system".into()).to_ascii_lowercase();
    if !matches!(date_order.as_str(), "system" | "weekday-day" | "day-weekday" | "month-day" | "day-month") {
        return Err(format!("invalid date_order '{date_order}'"));
    }

    let date_format = meta.remove("date_format").unwrap_or_default();
    validate_template("date_format", &date_format, &["weekday", "day", "month"])?;
    if !has_weekdays && date_format.contains("{weekday}") {
        return Err("'date_format' uses {weekday}, which requires 'weekdays' to define 7 names".into());
    }
    if date_format.is_empty() && !has_weekdays && matches!(date_order.as_str(), "weekday-day" | "day-weekday") {
        return Err(format!("'date_order' '{date_order}' requires 'weekdays' to define 7 names"));
    }

    let moment_format = meta.remove("moment_format").unwrap_or_default();
    validate_template("moment_format", &moment_format, &["weekday", "time"])?;
    if !has_weekdays && moment_format.contains("{weekday}") {
        return Err("'moment_format' uses {weekday}, which requires 'weekdays' to define 7 names".into());
    }

    let am_format = meta.remove("am_format").unwrap_or_default();
    validate_template("am_format", &am_format, &["time"])?;
    let pm_format = meta.remove("pm_format").unwrap_or_default();
    validate_template("pm_format", &pm_format, &["time"])?;

    let meridiem_first = parse_bool("meridiem_first", meta.remove("meridiem_first").as_deref().unwrap_or("no"))?;
    let meridiem_space = parse_bool("meridiem_space", meta.remove("meridiem_space").as_deref().unwrap_or("no"))?;

    let lang = ParsedLanguage {
        code,
        name,
        menu_name,
        aliases,
        settings_code,
        locales,
        text_locale,
        time_locale,
        weekdays,
        has_weekdays,
        date_format,
        date_order,
        moment_format,
        am_format,
        pm_format,
        meridiem_first,
        meridiem_space,
        english_contexts,
        strings: strings.into_iter().collect(),
        context: context.into_iter().map(|((c, k), v)| (c, k, v)).collect(),
    };
    validate_placeholders(&lang)?;
    Ok(lang)
}

fn parse_bool(field: &str, raw: &str) -> Result<bool, String> {
    match raw.to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" => Ok(true),
        "no" | "false" | "0" | "" => Ok(false),
        other => Err(format!("invalid {field} value '{other}' (expected yes or no)")),
    }
}

/// Validates every translation entry keeps the same placeholders as its English key
/// and uses no Rust format specifiers (such as `{x:.1}`).
pub fn validate_placeholders(lang: &ParsedLanguage) -> Result<(), String> {
    for (en, tr_val) in &lang.strings {
        check_pair(&lang.code, en, tr_val, en)?;
    }
    for (ctx, en, tr_val) in &lang.context {
        check_pair(&lang.code, en, tr_val, &format!("{ctx}|{en}"))?;
    }
    Ok(())
}

fn check_pair(code: &str, en: &str, tr_val: &str, label: &str) -> Result<(), String> {
    let want = placeholders(en);
    let got = placeholders(tr_val);
    if want != got {
        return Err(format!("[{code}] placeholder mismatch for '{label}': expected {want:?}, got {got:?}"));
    }
    for p in &want {
        if p.contains(':') {
            return Err(format!("[{code}] format specs are preformatted, not allowed in language files: '{label}'"));
        }
    }
    Ok(())
}

pub fn placeholders(s: &str) -> Vec<String> {
    let mut list = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        list.push(after[..close].to_string());
        rest = &after[close + 1..];
    }
    list.sort();
    list
}

/// Validates uniqueness across all loaded languages and sorts them with `en` first.
pub fn validate_all(langs: &mut [ParsedLanguage]) -> Result<(), String> {
    let mut seen_codes: BTreeSet<String> = BTreeSet::new();
    let mut seen_locales: BTreeMap<String, String> = BTreeMap::new();
    for lang in langs.iter() {
        let code_key = lang.code.to_ascii_lowercase();
        if !seen_codes.insert(code_key) {
            return Err(format!("duplicate language code '{}'", lang.code));
        }
        for alias in &lang.aliases {
            if !seen_codes.insert(alias.to_ascii_lowercase()) {
                return Err(format!("language alias '{alias}' in '{}' collides with another code or alias", lang.code));
            }
        }
        for locale in &lang.locales {
            let norm = locale.to_ascii_lowercase().replace('_', "-");
            if let Some(prev) = seen_locales.insert(norm.clone(), lang.code.clone()) {
                return Err(format!("duplicate locale '{norm}' in '{}' (already declared in '{prev}')", lang.code));
            }
        }
    }
    if !langs.iter().any(|l| l.code == "en") {
        return Err("missing base language file 'en.txt' (code = en)".into());
    }
    langs.sort_by(|a, b| (a.code != "en", &a.code).cmp(&(b.code != "en", &b.code)));
    Ok(())
}

fn validate_locale_tag(field: &str, tag: &str) -> Result<(), String> {
    if tag.is_empty() {
        return Err(format!("'{field}' cannot be empty"));
    }
    for subtag in tag.split(['-', '_']) {
        if subtag.is_empty() || !subtag.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(format!("invalid {field} '{tag}': expected ASCII BCP-47-style subtags separated by '-' or '_'"));
        }
    }
    Ok(())
}

fn split_list(raw: &str, lowercase: bool) -> Result<Vec<String>, String> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in raw.split(',') {
        let item = part.trim();
        if item.is_empty() {
            return Err(format!("empty item in list '{raw}'"));
        }
        out.push(if lowercase { item.to_ascii_lowercase() } else { item.to_string() });
    }
    Ok(out)
}

fn validate_template(field: &str, template: &str, allowed: &[&str]) -> Result<(), String> {
    let mut chars = template.char_indices();
    while let Some((i, ch)) = chars.next() {
        match ch {
            '}' => return Err(format!("stray '}}' in {field} template '{template}'")),
            '{' => {
                let start = i + ch.len_utf8();
                let mut end = None;
                for (j, inner) in chars.by_ref() {
                    if inner == '{' {
                        return Err(format!("nested '{{' in {field} template '{template}'"));
                    }
                    if inner == '}' {
                        end = Some(j);
                        break;
                    }
                }
                let Some(end) = end else {
                    return Err(format!("unclosed '{{' in {field} template '{template}'"));
                };
                let key = &template[start..end];
                if !allowed.contains(&key) {
                    return Err(format!("unknown placeholder '{{{key}}}' in {field} template '{template}'"));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn split_entry(line: &str) -> Result<(String, String), String> {
    if line.starts_with('"') {
        let (key, rest) = parse_quoted(line)?;
        let rest = rest.trim_start();
        let Some(after_eq) = rest.strip_prefix('=') else {
            return Err("expected '=' after quoted key".into());
        };
        let value = parse_atom(after_eq)?;
        Ok((key, value))
    } else {
        let Some((k, v)) = line.split_once('=') else {
            return Err("expected 'key = value'".into());
        };
        let key = k.trim().to_string();
        let value = parse_atom(v)?;
        Ok((key, value))
    }
}

fn parse_atom(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.starts_with('"') {
        let (value, rest) = parse_quoted(s)?;
        if !rest.trim().is_empty() {
            return Err(format!("unexpected trailing text after quoted string: '{rest}'"));
        }
        Ok(value)
    } else {
        Ok(s.to_string())
    }
}

fn parse_quoted(input: &str) -> Result<(String, &str), String> {
    let mut chars = input.char_indices();
    let Some((_, '"')) = chars.next() else {
        return Err("expected '\"'".into());
    };
    let mut out = String::new();
    while let Some((i, ch)) = chars.next() {
        match ch {
            '"' => return Ok((out, &input[i + ch.len_utf8()..])),
            '\\' => {
                let Some((_, esc)) = chars.next() else {
                    return Err("unterminated escape sequence".into());
                };
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'u' => {
                        let Some((_, '{')) = chars.next() else {
                            return Err("expected '{' after '\\u'".into());
                        };
                        let mut hex = String::new();
                        let mut closed = false;
                        for (_, h) in chars.by_ref() {
                            if h == '}' {
                                closed = true;
                                break;
                            }
                            hex.push(h);
                        }
                        if !closed || hex.is_empty() {
                            return Err(format!("invalid unicode escape '\\u{{{hex}}}'"));
                        }
                        let code = u32::from_str_radix(&hex, 16)
                            .map_err(|_| format!("invalid unicode escape '\\u{{{hex}}}'"))?;
                        let ch = char::from_u32(code)
                            .ok_or_else(|| format!("out-of-range unicode escape '\\u{{{hex}}}'"))?;
                        out.push(ch);
                    }
                    other => return Err(format!("unknown escape sequence '\\{other}'")),
                }
            }
            other => out.push(other),
        }
    }
    Err("unterminated quoted string".into())
}
