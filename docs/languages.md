# Adding a language

Each language in Skylight is one UTF-8 file under `crates/skylight/lang/<code>.txt`.
`crates/skylight/build.rs` embeds every `.txt` file in that folder at build time,
and the Settings **Language** dropdown (`Item::List`) lists them automatically
after **System**. You do not need to edit any Rust code to add a language.

## 1. Create the file

Name the file after its BCP-47 tag, for example `crates/skylight/lang/fr.txt` or
`crates/skylight/lang/pt-BR.txt`. The `code` key inside the file must match the
filename without `.txt`.

Start with the metadata header, then add optional `[context.<name>]` sections and
the `[strings]` section:

```ini
# French
code = fr
name = Français
menu_name = French (Français)
aliases = french
locales = fr
text_locale = fr-fr

# Optional: Sunday through Saturday. Leave empty to use the OS date format.
weekdays = dim, lun, mar, mer, jeu, ven, sam
date_format = {weekday} {day}
date_order = weekday-day
# Optional: used when a time is at least 20 hours away.
moment_format = {weekday} {time}
# Optional: used on Linux when strftime does not localize AM/PM.
am_format =
pm_format =
# Optional: yes when 12-hour times put AM/PM before the hour (for example zh-CN, tr).
meridiem_first = no
# Optional: yes to place a space after the leading meridiem (for example Turkish "tt h:mm" / "a h:mm").
meridiem_space = no

[context.ai]
On = Activé
Off = Désactivé

[strings]
Language = Langue
System = Système
```

## 2. Metadata fields

| Key | Required | Meaning |
| --- | --- | --- |
| `code` | yes | BCP-47 tag matching the filename stem (cannot be `system`). |
| `name` | yes | Native language name. |
| `menu_name` | no | Label shown in the Settings dropdown (for example `Chinese (简体中文)`). Defaults to `name`. |
| `aliases` | no | Comma-separated older names accepted in `settings.txt`. |
| `settings_code` | no | Value written to `settings.txt` for backwards compatibility; must match `code` or one of `aliases` (used by `en` -> `english`, `zh-CN` -> `chinese`, `tr` -> `turkish`, `km` -> `khmer`). |
| `locales` | no | Comma-separated system locale prefixes matched by **System**. Matching is case-insensitive, treats `_` and `-` as equivalent, ignores `.UTF-8` / `@modifier` suffixes, and picks the longest matching prefix. Duplicate normalized prefixes across files are rejected. |
| `text_locale` | no | ASCII BCP-47-style locale tag (alphanumeric subtags separated by `-` or `_`) used by DirectWrite and Windows/macOS date formatting. Defaults to `code`. |
| `time_locale` | no | Optional ASCII BCP-47-style locale tag used by Windows `GetTimeFormatEx` (for example Khmer sets `en-us` so AM/PM stay in English). Defaults to `text_locale`. |
| `weekdays` | no | Empty, or 7 comma-separated names starting with Sunday. Also shown above the days of the calendar, in English if empty. Required if `date_format`, `moment_format`, or `date_order` uses `{weekday}` (`weekday-day` / `day-weekday`). |
| `date_format` | no | Date template using `{weekday}`, `{day}`, and `{month}`. Empty falls back to `date_order` or the OS format. |
| `date_order` | no | `system`, `weekday-day`, `day-weekday`, `month-day`, or `day-month`. `month-day` and `day-month` work without `weekdays`; `weekday-day` and `day-weekday` require 7 `weekdays`. |
| `moment_format` | no | Template for times ≥ 20 hours away using `{weekday}` and `{time}`. |
| `am_format` / `pm_format` | no | Templates using `{time}` for 12-hour AM/PM formatting on Linux. |
| `meridiem_first` | no | `yes` or `no`. Tells Windows and macOS to put AM/PM before the hour on 12-hour clocks while still respecting the user's 12/24-hour preference. |
| `meridiem_space` | no | `yes` or `no`. Adds a space after a leading meridiem (`tt h:mm` / `a h:mm`, as in Turkish). |
| `english_contexts` | no | Comma-separated `tr_ctx` contexts kept in English for this language (for example `discord` for Turkish and Khmer). |

## 3. Quoting, placeholders, and fallback

- Lines starting with `#` and blank lines are ignored.
- Leave out any string you have not translated yet; Skylight falls back to the
  English text in code. Do not leave empty values after `=`.
- Wrap a key or value in double quotes `"..."` whenever it has leading or
  trailing spaces, newlines (`\n`), carriage returns (`\r`), tabs (`\t`), quotes
  (`\"`), backslashes (`\\`), unicode escapes (`\u{200b}` for Khmer zero-width
  spaces), or `=` inside a key. Example:

  ```ini
  " min" = " min"
  "Outside the sandbox:\n" = "En dehors du bac à sable :\n"
  ```

- Keep every `{}` and `{name}` placeholder from the English key. Reordering them
  is fine. Do not add format specs like `{x:.1}`, and avoid stray `{` or `}` in
  date/moment templates.
- Use `[context.<name>]` only for short English words that need different
  translations in different places (for example `On` under `[context.ai]` vs
  `[context.theme]`).

## 4. Check your translation

`cargo build` validates metadata, duplicate keys, duplicate `locales`,
`text_locale`/`time_locale` syntax, weekday/template consistency, bad escapes,
stray/nested braces, and placeholder parity on every platform.

Run the i18n tests with `--nocapture` to print plain, context, and unused-key
coverage reports:

```sh
cargo test -p skylight i18n --locked -- --nocapture
```

Context overrides (`[context.*]`) are tracked separately and are not satisfied
by plain `[strings]` entries.

## 5. Notes and limitations

- Skylight starts in English by default (`Lang::default() = Lang::Code("en")`),
  while **System** remains available in the Settings dropdown and via
  `language = system` in `settings.txt`.
- The coverage report scans literal `tr("...")` / `tr_ctx("...", "...")` calls
  plus the known dynamic string tables (`theme::PRESETS`, settings tabs, fonts,
  platform startup/animation labels, power modes, plugin errors, and
  `"Outside the sandbox:\n"`). Future strings passed indirectly via new
  variables must be added to `collect_call_sites()` in `i18n.rs` to show up.
- All three platforms honor `weekdays`, `date_format`, `date_order`, and
  `moment_format`. When those are empty, Windows and macOS pass `text_locale`
  (and `time_locale` for Windows `GetTimeFormatEx`) while respecting the user's
  12/24-hour setting. On Linux, `am_format` / `pm_format` localize AM/PM from
  `strftime`.
