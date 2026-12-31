//! Adds this app's hooks to the AI tools' settings, and removes them. One tool
//! takes a plugin of its own instead, a file that is ours from end to end.

use crate::i18n::{fill, tr};
use crate::sources::ai::{home, name, AGENT, CURSOR, GROK, HOOKED, LOGGED, PLUGGED, TOOLS};
use serde_json::{json, Map, Value};
use std::{fs, io, path::{Path, PathBuf}};

const HOOK: &str = if cfg!(windows) { "skylight-hook.exe" } else { "skylight-hook" };
const EVENTS: [&str; 9] = [
    "SessionStart", "UserPromptSubmit", "PostToolUse", "PermissionRequest", "Notification", "Stop", "StopFailure",
    "Interrupt", "SessionEnd",
];
/// Steps worth telling, which are told as they begin. Anything else does not
/// start the hook program.
const STEPS: &str = "Edit|MultiEdit|Write|NotebookEdit|Read|Bash|PowerShell|Grep|Glob|WebSearch|WebFetch|Task|Agent";
/// The same for the third tool. Its commands are left out where they are asked
/// about, so that only one entry of ours has a say in them.
const AGENT_STEPS: &str = "write_to_file|replace_file_content|multi_replace_file_content|view_file|grep_search|find_by_name|list_dir|search_web|read_url_content";
/// The same for the fourth tool, by the names its two versions have for them.
const PLUGGED_STEPS: [&str; 14] = [
    "edit", "write", "apply_patch", "patch", "read", "bash", "shell", "grep", "glob", "list", "webfetch", "websearch", "task", "subagent",
];
/// Cursor names for the steps worth telling.
const CURSOR_STEPS: &str = "Shell|Read|Write|Grep|Delete|Task";
/// Grok names for the same, with the Claude aliases it still accepts.
const GROK_STEPS: &str = "search_replace|read_file|run_terminal_command|grep|list_dir|web_search|spawn_subagent|Bash|Read|Edit|Write|Grep|Glob";
/// Events Cursor is asked to report, besides a step, a question and a reply.
const CURSOR_EVENTS: [&str; 5] = ["sessionStart", "beforeSubmitPrompt", "postToolUse", "afterAgentResponse", "sessionEnd"];
/// The same for Grok, in the names its own hook files use.
const GROK_EVENTS: [&str; 8] = [
    "SessionStart", "SessionEnd", "UserPromptSubmit", "PostToolUse", "PostToolUseFailure", "StopFailure", "StopCancelled", "Notification",
];
/// Its plugin, with a few places to fill in.
const PLUGIN: &str = include_str!("opencode.js");
/// The first line of the plugin, by which it is known to be ours.
const MARK: &str = "// Skylight plugin for OpenCode.";
/// Our entry where a file has one entry for each program.
const OURS: &str = "skylight";
/// How long a tool lets the user think, and a finished session stay open for a
/// reply, in seconds. The island gives up a little earlier.
const ASKS: u32 = 300;
const REPLIES: u32 = 3600;
/// What the terminal says when a reply comes in, in place of "Stop hook feedback".
/// Versions that do not know the setting ignore it.
const REPLIED: &str = "Reply from Skylight";

/// What the user wants from the tools besides the usual.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extra {
    /// Ask on the island before each command of the third tool.
    pub commands: bool,
    /// Ask on the island before each command of Cursor.
    pub cursor_commands: bool,
    /// Ask on the island before each command of Grok.
    pub grok_commands: bool,
    /// Hear of each step as it begins.
    pub steps: bool,
}

/// A tool still waiting for a choice, or for another try.
pub struct Pending {
    pub tool: usize,
    pub trouble: Option<String>,
}

/// Leave a failed tool on the card for another try. "Not now" never writes
/// to the tool, even if it already has a settings file.
pub fn change(
    pending: &mut Vec<Pending>, tool: usize, on: bool, write: impl FnOnce() -> io::Result<()>,
) -> Option<String> {
    let entry = pending.iter_mut().find(|p| p.tool == tool);
    if on || entry.is_none() {
        if let Err(e) = write() {
            let why = fill(tr("{} was not changed: {e}"), &[("", &name(TOOLS[tool])), ("e", &e)]);
            if let Some(p) = entry {
                p.trouble = Some(why.clone());
            }
            return Some(why);
        }
    }
    pending.retain(|p| p.tool != tool);
    None
}

fn settings(tool: usize) -> PathBuf {
    if tool == 5 {
        return grok_folder().join("hooks/skylight.json");
    }
    home().join(match tool {
        0 => ".claude/settings.json",
        1 => ".codex/hooks.json",
        2 => ".gemini/config/hooks.json",
        4 => ".cursor/hooks.json",
        _ => return plugged_folder().join("plugins/skylight.js"),
    })
}

/// Grok's folder: `GROK_HOME` when that is set, otherwise `.grok` in the home folder.
fn grok_folder() -> PathBuf {
    grok_folder_from(std::env::var_os("GROK_HOME").as_deref())
}

fn grok_folder_from(set: Option<&std::ffi::OsStr>) -> PathBuf {
    match set.filter(|p| !p.is_empty()) {
        Some(folder) => PathBuf::from(folder),
        None => home().join(GROK),
    }
}

/// Where the fourth tool keeps its settings: `.config` in the home folder on
/// every system, unless `XDG_CONFIG_HOME` says otherwise.
fn plugged_folder() -> PathBuf {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    match set {
        Some(config) => config.join(PLUGGED.trim_start_matches(".config/")),
        None => home().join(PLUGGED),
    }
}

/// False when the tool is not installed, so there is nothing to connect.
pub fn available(tool: usize) -> bool {
    match tool {
        0 => home().join(HOOKED).is_dir(),
        1 => home().join(LOGGED).is_dir(),
        // The same tool as an app, for the terminal and as an editor.
        2 => ["", "-cli", "-ide"].iter().any(|kind| home().join(format!("{AGENT}{kind}")).is_dir()),
        3 => plugged_folder().is_dir(),
        4 => home().join(CURSOR).is_dir(),
        5 => grok_folder().is_dir(),
        _ => false,
    }
}

pub fn connected(tool: usize) -> bool {
    fs::read_to_string(settings(tool)).is_ok_and(|s| has_skylight_entry(&s, tool, false))
}

/// Whether anything of ours is structurally installed, under the old name too.
pub fn present(tool: usize) -> bool {
    fs::read_to_string(settings(tool)).is_ok_and(|s| has_skylight_entry(&s, tool, true))
}

/// Reads the currently authorized command-approval policy from the installed
/// hook entry of tool 2, Cursor or Grok. Returns `None` when not installed or
/// when the tool uses a different schema.
pub fn installed_commands(tool: usize) -> Option<bool> {
    let text = fs::read_to_string(settings(tool)).ok()?;
    match tool {
        2 => installed_commands_in(&text),
        4 => cursor_commands_in(&text),
        5 => grok_commands_in(&text),
        _ => None,
    }
}

fn parse_settings_json(text: &str) -> Option<Map<String, Value>> {
    let body = text.trim_start_matches('\u{feff}');
    if body.trim().is_empty() {
        return None;
    }
    serde_json::from_str::<Map<String, Value>>(body).ok()
}

/// Matches the hook executable basename. We intentionally do not pin to a
/// single absolute path so legacy `island-hook` migrations and upgrades that
/// relocate the install prefix continue to be recognized.
fn exe_matches_hook(path: &str, accept_old: bool) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    name.eq_ignore_ascii_case("skylight-hook")
        || name.eq_ignore_ascii_case("skylight-hook.exe")
        || (accept_old && (name.eq_ignore_ascii_case("island-hook") || name.eq_ignore_ascii_case("island-hook.exe")))
}

fn is_hook_exe(command: &str, has_args: bool, accept_old: bool) -> bool {
    let trimmed = command.trim();
    let exe = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split_once('"').map_or(rest, |(quoted, _)| quoted)
    } else if has_args {
        // Tool 0 stores the bare executable path in `command` and flags in `args`.
        trimmed
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };
    exe_matches_hook(exe, accept_old)
}

fn is_our_command_entry(value: &Value, accept_old: bool) -> bool {
    let has_args = value.get("args").and_then(Value::as_array).is_some();
    value.get("type").and_then(Value::as_str) == Some("command")
        && value.get("command").and_then(Value::as_str).is_some_and(|c| is_hook_exe(c, has_args, accept_old))
}

/// Cursor lists one command on each entry, without a type or a nested hooks array.
fn is_our_flat_entry(value: &Value, accept_old: bool) -> bool {
    value.get("hooks").is_none()
        && value.get("command").and_then(Value::as_str).is_some_and(|c| is_hook_exe(c, false, accept_old))
}

fn group_has_ours(group: &Value, accept_old: bool) -> bool {
    group
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hooks| hooks.iter().any(|h| is_our_command_entry(h, accept_old)))
}

fn ours_object_has_entry(ours: &Value, accept_old: bool) -> bool {
    let Some(obj) = ours.as_object() else { return false };
    let direct = |key: &str| {
        obj.get(key)
            .and_then(Value::as_array)
            .is_some_and(|list| list.iter().any(|e| is_our_command_entry(e, accept_old)))
    };
    let grouped = obj
        .get("PreToolUse")
        .and_then(Value::as_array)
        .is_some_and(|list| list.iter().any(|g| group_has_ours(g, accept_old)));
    direct("PreInvocation") || direct("Stop") || grouped
}

fn has_skylight_entry(text: &str, tool: usize, accept_old: bool) -> bool {
    if tool == 3 {
        return text.starts_with(MARK);
    }
    let Some(all) = parse_settings_json(text) else { return false };
    if tool == 2 {
        return all.get(OURS).is_some_and(|o| ours_object_has_entry(o, accept_old));
    }
    if tool == 4 {
        return all.get("hooks").and_then(Value::as_object).is_some_and(|hooks| {
            hooks.values().any(|list| {
                list.as_array().is_some_and(|entries| entries.iter().any(|e| is_our_flat_entry(e, accept_old)))
            })
        });
    }
    let in_hooks = all.get("hooks").and_then(Value::as_object).is_some_and(|hooks| {
        hooks.values().any(|list| {
            list.as_array()
                .is_some_and(|groups| groups.iter().any(|g| group_has_ours(g, accept_old)))
        })
    });
    let in_status = tool == 0 && all.get("statusLine").is_some_and(|s| is_our_command_entry(s, accept_old));
    in_hooks || in_status
}

fn installed_commands_in(text: &str) -> Option<bool> {
    let all = parse_settings_json(text)?;
    let groups = all.get(OURS)?.get("PreToolUse")?.as_array()?;
    for group in groups {
        if !group_has_ours(group, true) {
            continue;
        }
        match group.get("matcher").and_then(Value::as_str) {
            Some("^(ask_question|run_command)$") => return Some(true),
            Some("^ask_question$") => return Some(false),
            _ => {}
        }
    }
    None
}

fn command_mode(command: &str) -> Option<&str> {
    let rest = if let Some(quoted) = command.trim().strip_prefix('"') {
        quoted.split_once('"').map(|(_, rest)| rest.trim()).unwrap_or("")
    } else {
        command.trim().split_once(char::is_whitespace).map(|(_, rest)| rest.trim()).unwrap_or("")
    };
    rest.split_whitespace().next()
}

fn cursor_commands_in(text: &str) -> Option<bool> {
    let all = parse_settings_json(text)?;
    if !has_skylight_entry(text, 4, true) {
        return None;
    }
    let asked = all.get("hooks").and_then(|h| h.get("preToolUse")).and_then(Value::as_array).is_some_and(|entries| {
        entries.iter().any(|entry| {
            is_our_flat_entry(entry, true) && entry.get("command").and_then(Value::as_str).and_then(command_mode) == Some("ask")
        })
    });
    Some(asked)
}

fn grok_commands_in(text: &str) -> Option<bool> {
    let all = parse_settings_json(text)?;
    if !has_skylight_entry(text, 5, true) {
        return None;
    }
    let asked = all.get("hooks").and_then(|h| h.get("PreToolUse")).and_then(Value::as_array).is_some_and(|groups| {
        groups.iter().any(|group| {
            group.get("hooks").and_then(Value::as_array).is_some_and(|hooks| {
                hooks.iter().any(|h| {
                    is_our_command_entry(h, true) && h.get("command").and_then(Value::as_str).and_then(command_mode) == Some("ask")
                })
            })
        })
    });
    Some(asked)
}

/// Connects a tool, or brings the entries of an older version up to date.
/// For tool 2, any previously authorized command-interception policy in the
/// tool's own settings file takes precedence over `extra` so editing
/// `settings.txt` while Skylight is closed cannot alter command permissions.
pub fn renew(tool: usize, extra: Extra) -> io::Result<()> {
    let path = settings(tool);
    let exe = target().to_string_lossy().replace('\\', "/");
    renew_at(&path, &exe, tool, extra, |current| {
        // Elsewhere an installer brings a newer hook program; on a Mac the app does.
        if cfg!(target_os = "macos") || !current || !target().exists() {
            place()?;
        }
        Ok(())
    })?;
    Ok(())
}

/// `place` is told whether the entries are current. It comes before the tool is
/// pointed at the hook program, so one that fails is tried again the next time.
fn renew_at(
    path: &Path, exe: &str, tool: usize, extra: Extra, place: impl FnOnce(bool) -> io::Result<()>,
) -> io::Result<bool> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let extra = match tool {
        // Only preserve command interception when positively established from
        // the existing hook entry; never fall back to settings.txt during
        // startup renewal.
        2 => Extra { commands: installed_commands_in(&text).unwrap_or(false), ..extra },
        4 => Extra { cursor_commands: cursor_commands_in(&text).unwrap_or(false), ..extra },
        5 => Extra { grok_commands: grok_commands_in(&text).unwrap_or(false), ..extra },
        _ => extra,
    };
    let current = if tool == 3 {
        text == plugin(exe, extra)
    } else if tool == 5 {
        parse_settings_json(&text).is_some_and(|now| now == grok_hooks(exe, extra))
    } else {
        parse_settings_json(&text).is_some_and(|now| {
            let mut new = now.clone();
            remove(&mut new);
            add(&mut new, exe, tool, extra).is_ok() && new == now
        })
    };
    place(current)?;
    if !current {
        write(path, Some(exe), tool, extra)?;
        return Ok(true);
    }
    Ok(false)
}

pub fn set(tool: usize, on: bool, extra: Extra) -> io::Result<()> {
    let exe = if on { Some(place()?) } else { None };
    write(&settings(tool), exe.as_deref(), tool, extra)
}

/// Takes our entries out of every tool.
pub fn leave() {
    for tool in (0..TOOLS.len()).filter(|t| present(*t)) {
        let _ = set(tool, false, Extra::default());
    }
}

/// The plugin of the fourth tool, that runs the hook program `exe`.
fn plugin(exe: &str, extra: Extra) -> String {
    let steps: &[&str] = if extra.steps { &PLUGGED_STEPS } else { &[] };
    PLUGIN
        // A copy of the source can have the other line ends.
        .replace("\r\n", "\n")
        .replace("__STEPS__", &json!(steps).to_string())
        .replace("__ASKS__", &ASKS.to_string())
        .replace("__REPLIES__", &REPLIES.to_string())
        // Last, as a path may hold anything.
        .replace("__HOOK__", &json!(exe).to_string())
}

/// Puts the plugin in place, or takes it away. A file of the same name that is
/// not ours stays as it is.
fn write_plugin(path: &Path, exe: Option<&str>, extra: Extra) -> io::Result<()> {
    let old = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let foreign = old.as_ref().is_some_and(|text| !has_skylight_entry(text, 3, false));
    let Some(exe) = exe else {
        return if old.is_some() && !foreign { fs::remove_file(path) } else { Ok(()) };
    };
    if foreign {
        return Err(io::Error::other(tr("unexpected settings layout")));
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // The tool only loads files that end in `js` or `ts`.
    let new = path.with_extension("js.skylight-new");
    fs::write(&new, plugin(exe, extra))?;
    fs::rename(new, path)
}

/// Rewrites one settings file, with our entries for `exe` or without them.
fn grok_hooks(exe: &str, extra: Extra) -> Map<String, Value> {
    let mut all = Map::new();
    let _ = add(&mut all, exe, 5, extra);
    all
}

/// Puts Grok's own hook file in place, or takes it away. A file of the same
/// name that is not ours stays as it is. Other Grok settings are never touched.
fn write_grok(path: &Path, exe: Option<&str>, extra: Extra) -> io::Result<()> {
    let old = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let foreign = old.as_ref().is_some_and(|text| !text.trim().is_empty() && !has_skylight_entry(text, 5, true));
    let Some(exe) = exe else {
        return if old.is_some() && !foreign { fs::remove_file(path) } else { Ok(()) };
    };
    if foreign {
        return Err(io::Error::other(tr("unexpected settings layout")));
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("json.skylight-new");
    fs::write(&new, serde_json::to_string_pretty(&grok_hooks(exe, extra))? + "\n")?;
    fs::rename(new, path)
}

fn write(path: &Path, exe: Option<&str>, tool: usize, extra: Extra) -> io::Result<()> {
    if tool == 3 {
        return write_plugin(path, exe, extra);
    }
    if tool == 5 {
        return write_grok(path, exe, extra);
    }
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if exe.is_none() {
                return Ok(());
            }
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            "{}".into()
        }
        Err(e) => return Err(e),
    };
    // Some editors put an invisible mark at the start.
    let body = text.trim_start_matches('\u{feff}');
    // Refuse to touch a file we cannot fully understand.
    let mut all: Map<String, Value> = if body.trim().is_empty() { Map::new() } else { serde_json::from_str(body)? };
    remove(&mut all);
    if let Some(exe) = exe {
        add(&mut all, exe, tool, extra)?;
        // Not over the copy from before we first came.
        if path.exists() && !has_skylight_entry(&text, tool, false) {
            fs::write(path.with_extension("json.before-skylight"), &text)?;
        }
    }
    // A Cursor file that Skylight created holds only the version after we leave.
    if tool == 4 && exe.is_none() && cursor_only_version(&all) {
        return fs::remove_file(path);
    }
    let new = path.with_extension("json.skylight-new");
    fs::write(&new, serde_json::to_string_pretty(&all)? + "\n")?;
    fs::rename(new, path)
}

fn cursor_only_version(all: &Map<String, Value>) -> bool {
    all.len() == 1 && all.get("version") == Some(&json!(1))
        || all.is_empty()
}

/// Where the hook program comes from: the folder this program is in.
fn source() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(HOOK))
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
/// False when the hook program is missing, so this is not a whole copy.
pub fn complete() -> bool {
    source().is_ok_and(|hook| hook.exists())
}

/// Where the tools find the hook program.
fn target() -> PathBuf {
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    #[cfg(target_os = "macos")]
    let base = crate::boot::folder();
    #[cfg(target_os = "linux")]
    let base = crate::boot::folder("XDG_DATA_HOME", ".local/share");
    base.join("Skylight").join(HOOK)
}

/// Copies the hook program somewhere stable and returns its path.
fn place() -> io::Result<String> {
    let to = target();
    if let Some(base) = to.parent() {
        fs::create_dir_all(base)?;
    }
    let from = source()?;
    // Copying fails while the program runs, so leave an equal one alone.
    if fs::read(&from)? != fs::read(&to).unwrap_or_default() {
        // Linux refuses to write over a program that runs, but not to replace
        // it, and on a Mac writing into one that was run breaks its signature.
        #[cfg(not(windows))]
        let _ = fs::remove_file(&to);
        fs::copy(from, &to)?;
    }
    Ok(to.to_string_lossy().replace('\\', "/"))
}

fn add(all: &mut Map<String, Value>, exe: &str, tool: usize, extra: Extra) -> io::Result<()> {
    let odd = || io::Error::other(tr("unexpected settings layout"));
    // For tools that take one line instead of a program and its arguments.
    let line = |mode: &str| if exe.contains(' ') { format!("\"{exe}\" {mode}") } else { format!("{exe} {mode}") };
    let run = |mode: &str, time: u32| json!({ "type": "command", "command": line(&format!("{mode} {tool}")), "timeout": time });
    if tool == 4 {
        if !all.contains_key("version") {
            all.insert("version".into(), json!(1));
        }
        let hooks = all.entry("hooks").or_insert_with(|| json!({})).as_object_mut().ok_or_else(odd)?;
        let mut push = |event: &str, entry: Value| {
            hooks.entry(event).or_insert_with(|| json!([])).as_array_mut().ok_or_else(odd).map(|list| list.push(entry))
        };
        for event in CURSOR_EVENTS {
            push(event, json!({ "command": line(&format!("event {tool}")), "timeout": 5 }))?;
        }
        // Ask first, so a command waits for the island before a step is told.
        if extra.cursor_commands {
            push("preToolUse", json!({ "command": line(&format!("ask {tool}")), "matcher": "Shell", "timeout": ASKS }))?;
        }
        // `preToolUse` is a permission hook: allow proceeds and a missing answer
        // blocks. Steps are told after the tool runs, where no answer is needed.
        if extra.steps {
            push("postToolUse", json!({ "command": line(&format!("step {tool}")), "matcher": CURSOR_STEPS, "timeout": 5 }))?;
        }
        return push("stop", json!({ "command": line(&format!("reply {tool}")), "timeout": REPLIES, "loop_limit": Value::Null }));
    }
    if tool == 5 {
        let hooks = all.entry("hooks").or_insert_with(|| json!({})).as_object_mut().ok_or_else(odd)?;
        let mut push = |event: &str, group: Value| {
            hooks.entry(event).or_insert_with(|| json!([])).as_array_mut().ok_or_else(odd).map(|list| list.push(group))
        };
        for event in GROK_EVENTS {
            push(event, json!({ "hooks": [run("event", 5)] }))?;
        }
        if extra.grok_commands {
            push("PreToolUse", json!({ "matcher": "run_terminal_command|Bash", "hooks": [run("ask", ASKS)] }))?;
        }
        if extra.steps {
            let steps = if extra.grok_commands {
                "search_replace|read_file|grep|list_dir|web_search|spawn_subagent|Read|Edit|Write|Grep|Glob"
            } else {
                GROK_STEPS
            };
            push("PreToolUse", json!({ "matcher": steps, "hooks": [run("step", 5)] }))?;
        }
        return push("Stop", json!({ "hooks": [run("reply", REPLIES)] }));
    }
    if tool == 2 {
        let asks = if extra.commands { "^(ask_question|run_command)$" } else { "^ask_question$" };
        let ours = all.entry(OURS).or_insert_with(|| json!({})).as_object_mut().ok_or_else(odd)?;
        ours.entry("PreInvocation").or_insert_with(|| json!([])).as_array_mut().ok_or_else(odd)?.push(run("event", 5));
        ours.entry("PreToolUse")
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(odd)?
            .push(json!({ "matcher": asks, "hooks": [run("ask", ASKS)] }));
        if let Some(list) = ours["PreToolUse"].as_array_mut().filter(|_| extra.steps) {
            let steps = if extra.commands { format!("^({AGENT_STEPS})$") } else { format!("^({AGENT_STEPS}|run_command)$") };
            list.push(json!({ "matcher": steps, "hooks": [run("step", 5)] }));
        }
        ours.entry("Stop").or_insert_with(|| json!([])).as_array_mut().ok_or_else(odd)?.push(run("reply", ASKS));
        return Ok(());
    }
    let hooks = all.entry("hooks").or_insert_with(|| json!({})).as_object_mut().ok_or_else(odd)?;
    let mut push = |event: &str, group: Value| {
        hooks.entry(event).or_insert_with(|| json!([])).as_array_mut().ok_or_else(odd).map(|list| list.push(group))
    };
    if tool == 1 {
        // Its log tells the rest.
        push("PermissionRequest", json!({ "hooks": [run("ask", ASKS)] }))?;
        return push("PreToolUse", json!({ "matcher": "^request_user_input$", "hooks": [run("ask", ASKS)] }));
    }
    for event in EVENTS {
        let entry = match event {
            // Only this one makes the tool wait for an answer.
            "PermissionRequest" => json!({ "type": "command", "command": exe, "args": ["ask"], "timeout": ASKS }),
            // Stays in the background, and wakes the session with a reply.
            "Stop" => json!({ "type": "command", "command": exe, "args": ["reply"], "asyncRewake": true, "rewakeSummary": REPLIED, "timeout": REPLIES }),
            _ => json!({ "type": "command", "command": exe, "args": ["event"], "async": true }),
        };
        push(event, json!({ "hooks": [entry] }))?;
    }
    if extra.steps {
        push("PreToolUse", json!({ "matcher": STEPS, "hooks": [{ "type": "command", "command": exe, "args": ["step"], "async": true }] }))?;
    }
    // Never replace a status line the user made.
    if !all.contains_key("statusLine") {
        all.insert("statusLine".into(), json!({ "type": "command", "command": line("status") }));
    }
    Ok(())
}

fn prune_hook_groups(list: &mut Vec<Value>, ours: &impl Fn(&Value) -> bool) -> bool {
    let mut removed_any = false;
    list.retain_mut(|group| {
        let Some(hooks) = group
            .as_object_mut()
            .and_then(|g| g.get_mut("hooks"))
            .and_then(Value::as_array_mut)
        else {
            // Preserve malformed or unknown group structures untouched.
            return true;
        };
        let before = hooks.len();
        hooks.retain(|h| !ours(h));
        if hooks.len() != before {
            removed_any = true;
        }
        // Drop the group only if filtering emptied its hooks array.
        !hooks.is_empty() || before == 0
    });
    removed_any
}

fn remove(all: &mut Map<String, Value>) {
    let ours = |v: &Value| is_our_command_entry(v, true);
    if let Some(obj) = all.get_mut(OURS).and_then(Value::as_object_mut) {
        let mut had_ours = false;
        for key in ["PreInvocation", "Stop"] {
            if let Some(list) = obj.get_mut(key).and_then(Value::as_array_mut) {
                let before = list.len();
                list.retain(|e| !ours(e));
                if list.len() != before {
                    had_ours = true;
                }
                if list.is_empty() && before > 0 {
                    obj.shift_remove(key);
                }
            }
        }
        if let Some(list) = obj.get_mut("PreToolUse").and_then(Value::as_array_mut) {
            let before = list.len();
            if prune_hook_groups(list, &ours) {
                had_ours = true;
            }
            if list.is_empty() && before > 0 {
                obj.shift_remove("PreToolUse");
            }
        }
        if had_ours && obj.is_empty() {
            all.shift_remove(OURS);
        }
    }
    if let Some(hooks) = all.get_mut("hooks").and_then(Value::as_object_mut) {
        let before = hooks.len();
        hooks.retain(|_, list| {
            let Some(list) = list.as_array_mut() else { return true };
            let had = list.len();
            prune_hook_groups(list, &ours);
            list.retain(|entry| !is_our_flat_entry(entry, true));
            !list.is_empty() || had == 0
        });
        if hooks.is_empty() && before > 0 {
            all.shift_remove("hooks");
        }
    }
    if all.get("statusLine").is_some_and(ours) {
        all.shift_remove("statusLine");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Extra = Extra { commands: false, cursor_commands: false, grok_commands: false, steps: false };
    const ASKED: Extra = Extra { commands: true, cursor_commands: false, grok_commands: false, steps: false };
    const STEPPED: Extra = Extra { commands: false, cursor_commands: false, grok_commands: false, steps: true };
    const CURSOR_ASKED: Extra = Extra { commands: false, cursor_commands: true, grok_commands: false, steps: false };
    const GROK_ASKED: Extra = Extra { commands: false, cursor_commands: false, grok_commands: true, steps: false };

    #[test]
    fn only_failed_tools_still_need_an_answer() {
        let mut pending: Vec<_> = (0..3).map(|tool| Pending { tool, trouble: None }).collect();
        let mut tried = vec![];
        for i in 0..3 {
            change(&mut pending, i, true, || {
                tried.push(i);
                if i == 1 { Err(io::Error::other("read only")) } else { Ok(()) }
            });
        }
        assert_eq!(tried, [0, 1, 2]);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].tool, 1);
        assert_eq!(pending[0].trouble.as_deref(), Some("Codex was not changed: read only"));
        change(&mut pending, 1, false, || panic!("Not now must leave settings alone"));
        assert!(pending.is_empty());
    }

    fn object(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn adding_then_removing_restores_everything() {
        let mine = object(json!({
            "theme": "dark",
            "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "my-own" }] }] },
            "statusLine": { "type": "command", "command": "my-line" }
        }));
        let mut all = mine.clone();
        add(&mut all, "C:/x/skylight-hook.exe", 0, NONE).unwrap();
        assert_eq!(all["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(all["statusLine"]["command"], "my-line");
        remove(&mut all);
        assert_eq!(all, mine);
    }

    #[test]
    fn file_round_trip_keeps_a_copy_and_refuses_broken_files() {
        let dir = std::env::temp_dir().join(format!("skylight-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let mine = "{\n  \"theme\": \"dark\"\n}\n";
        fs::write(&file, mine).unwrap();
        write(&file, Some("C:/x/skylight-hook.exe"), 0, NONE).unwrap();
        assert!(has_skylight_entry(&fs::read_to_string(&file).unwrap(), 0, false));
        assert_eq!(fs::read_to_string(dir.join("settings.json.before-skylight")).unwrap(), mine);
        write(&file, None, 0, NONE).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), mine);
        for odd in ["", "\u{feff}{}"] {
            fs::write(&file, odd).unwrap();
            write(&file, Some("C:/x/skylight-hook.exe"), 0, NONE).unwrap();
            assert!(has_skylight_entry(&fs::read_to_string(&file).unwrap(), 0, false));
        }
        fs::write(&file, "{ // not plain json").unwrap();
        assert!(write(&file, Some("x/skylight-hook.exe"), 0, NONE).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{ // not plain json");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn entries_from_the_old_name_are_replaced() {
        let mine = object(json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "my-own" }] }] } }));
        let (mut old, mut new) = (mine.clone(), mine.clone());
        add(&mut old, "C:/x/island-hook.exe", 0, NONE).unwrap();
        add(&mut new, "C:/y/skylight-hook.exe", 0, NONE).unwrap();
        remove(&mut old);
        assert_eq!(old, mine);
        add(&mut old, "C:/y/skylight-hook.exe", 0, NONE).unwrap();
        assert_eq!(old, new);
    }

    #[test]
    fn works_on_empty_settings_and_never_doubles() {
        let mut all = Map::new();
        for _ in 0..2 {
            remove(&mut all);
            add(&mut all, "C:/x/skylight-hook.exe", 0, NONE).unwrap();
        }
        assert_eq!(all["hooks"].as_object().unwrap().len(), EVENTS.len());
        assert_eq!(all["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert_eq!(all["hooks"]["Stop"][0]["hooks"][0]["rewakeSummary"], REPLIED);
        remove(&mut all);
        assert!(all.is_empty());
    }

    #[test]
    fn every_tool_gets_its_own_entries_and_loses_only_those() {
        let mine = [
            json!({ "theme": "dark" }),
            json!({ "description": "mine", "hooks": { "PreToolUse": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": "my-own" }] }] } }),
            json!({ "lint": { "Stop": [{ "command": "my-own" }] } }),
        ];
        for (tool, mine) in mine.into_iter().map(object).enumerate() {
            let mut all = mine.clone();
            add(&mut all, "C:/a b/skylight-hook.exe", tool, NONE).unwrap();
            assert!(Value::Object(all.clone()).to_string().contains("ask"));
            remove(&mut all);
            assert_eq!(all, mine);
        }
    }

    #[test]
    fn nothing_is_made_for_a_tool_that_was_never_connected() {
        let file = std::env::temp_dir().join(format!("skylight-none-{}", std::process::id())).join("hooks.json");
        write(&file, None, 1, NONE).unwrap();
        assert!(!file.parent().unwrap().exists());
    }

    #[test]
    fn commands_are_asked_about_only_when_wanted() {
        for commands in [false, true] {
            let mut all = Map::new();
            add(&mut all, "C:/x/skylight-hook.exe", 2, Extra { commands, steps: true, ..NONE }).unwrap();
            assert_eq!(all[OURS]["PreToolUse"][0]["matcher"].as_str().unwrap().contains("run_command"), commands);
            // Never two entries of ours for one call, and the wish is still read from the first.
            assert_eq!(all[OURS]["PreToolUse"][1]["matcher"].as_str().unwrap().contains("run_command"), !commands);
            assert_eq!(installed_commands_in(&Value::Object(all).to_string()), Some(commands));
        }
    }

    #[test]
    fn the_plugin_is_one_file_of_our_own() {
        let dir = std::env::temp_dir().join(format!("skylight-plugin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("plugins/skylight.js");
        // Nothing is made for one that was never connected.
        write(&file, None, 3, STEPPED).unwrap();
        assert!(!dir.exists());

        write(&file, Some("C:/a \"b\"/skylight-hook.exe"), 3, STEPPED).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(has_skylight_entry(&text, 3, false) && has_skylight_entry(&text, 3, true));
        assert!(text.contains(r#"const HOOK = "C:/a \"b\"/skylight-hook.exe";"#));
        assert!(text.contains(r#"const STEPS = ["edit","#) && !text.contains("__"), "every place is filled in");
        // OpenCode 1 starts `server` and OpenCode 2 `setup`. The second takes no other export.
        assert!(text.contains(r#"export default { id: "skylight", server, setup };"#) && text.matches("\nexport ").count() == 1);
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);

        // Brought up to date only when something changed.
        assert!(!renew_at(&file, "C:/a \"b\"/skylight-hook.exe", 3, STEPPED, |_| Ok(())).unwrap());
        assert!(renew_at(&file, "C:/a \"b\"/skylight-hook.exe", 3, NONE, |_| Ok(())).unwrap());
        assert!(fs::read_to_string(&file).unwrap().contains("const STEPS = [];"));
        write(&file, None, 3, NONE).unwrap();
        assert!(!file.exists() && file.parent().unwrap().exists());

        // A file of the user under the same name is neither changed nor removed.
        let mine = "export const Mine = async () => ({});\n";
        fs::write(&file, mine).unwrap();
        assert!(!has_skylight_entry(mine, 3, true));
        assert!(write(&file, Some("x/skylight-hook"), 3, NONE).is_err());
        write(&file, None, 3, NONE).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), mine);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn steps_are_heard_only_when_wanted() {
        for tool in [0, 2] {
            let (mut with, mut without) = (Map::new(), Map::new());
            add(&mut with, "C:/a b/skylight-hook.exe", tool, STEPPED).unwrap();
            add(&mut without, "C:/a b/skylight-hook.exe", tool, NONE).unwrap();
            let text = |all: &Map<String, Value>| Value::Object(all.clone()).to_string();
            assert!(!text(&without).contains("step"), "tool {tool}");
            assert!(text(&with).contains("step") && has_skylight_entry(&text(&with), tool, false), "tool {tool}");
            remove(&mut with);
            assert!(with.is_empty(), "tool {tool}");
        }
        // It runs beside the tool, which does not wait for it.
        let mut all = Map::new();
        add(&mut all, "C:/x/skylight-hook.exe", 0, STEPPED).unwrap();
        assert_eq!(all["hooks"]["PreToolUse"][0]["hooks"][0]["async"], true);
    }

    #[test]
    fn every_step_that_is_heard_says_something() {
        for tool in STEPS.split('|').chain(AGENT_STEPS.split('|')).chain(["run_command"]) {
            assert!(skylight_hook::step::step(tool, &json!({})).is_some(), "{tool}");
        }
        // The hook program puts these into the words of the first tool before it looks.
        for tool in PLUGGED_STEPS {
            assert!(skylight_hook::step::step(skylight_hook::step::plugged(tool), &json!({})).is_some(), "{tool}");
        }
        for tool in CURSOR_STEPS.split('|') {
            assert!(skylight_hook::step::step(tool, &json!({})).is_some(), "{tool}");
        }
        for tool in GROK_STEPS.split('|') {
            assert!(skylight_hook::step::step(skylight_hook::step::grok(tool), &json!({})).is_some(), "{tool}");
        }
    }

    #[test]
    fn switching_steps_on_and_off_leaves_the_rest_alone() {
        let dir = std::env::temp_dir().join(format!("skylight-steps-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let mine = json!({ "hooks": { "PreToolUse": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": "my-own" }] }] } });
        fs::write(&file, mine.to_string()).unwrap();
        let now = || serde_json::from_str::<Value>(&fs::read_to_string(&file).unwrap()).unwrap();
        write(&file, Some("C:/x/skylight-hook.exe"), 0, NONE).unwrap();
        let before = now();
        assert!(renew_at(&file, "C:/x/skylight-hook.exe", 0, STEPPED, |_| Ok(())).unwrap());
        assert_eq!(now()["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
        // Nothing more to do at the next start.
        assert!(!renew_at(&file, "C:/x/skylight-hook.exe", 0, STEPPED, |_| Ok(())).unwrap());
        assert!(renew_at(&file, "C:/x/skylight-hook.exe", 0, NONE, |_| Ok(())).unwrap());
        assert_eq!(now(), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn authorization_check_requires_structural_hook_entry() {
        // Genuine entries for all three tools and legacy island-hook name.
        for tool in 0..3 {
            let mut all = Map::new();
            add(&mut all, "C:/a b/skylight-hook.exe", tool, NONE).unwrap();
            let text = serde_json::to_string(&all).unwrap();
            assert!(has_skylight_entry(&text, tool, false), "tool {tool} new");
            assert!(has_skylight_entry(&text, tool, true), "tool {tool} old");

            let mut old = Map::new();
            add(&mut old, "/usr/local/bin/island-hook", tool, NONE).unwrap();
            let old_text = serde_json::to_string(&old).unwrap();
            assert!(!has_skylight_entry(&old_text, tool, false), "old must not satisfy connected()");
            assert!(has_skylight_entry(&old_text, tool, true), "old must satisfy present()");
        }

        // Spoofed marker strings in unrelated values, commands, or descriptions.
        let spoofed = [
            json!({ "theme": "skylight-hook" }),
            json!({ "description": "notes about skylight-hook" }),
            json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "echo skylight-hook" }] }] } }),
            json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "prompt", "command": "/bin/skylight-hook" }] }] } }),
            json!({ "skylight": { "note": "skylight-hook" } }),
            json!({ "skylight": { "Stop": [{ "type": "command", "command": "echo skylight-hook" }] } }),
            json!({ "statusLine": { "type": "command", "command": "echo skylight-hook" } }),
        ];
        for sample in spoofed {
            let text = serde_json::to_string(&sample).unwrap();
            for tool in 0..3 {
                assert!(!has_skylight_entry(&text, tool, false), "tool {tool} spoofed: {text}");
                assert!(!has_skylight_entry(&text, tool, true), "tool {tool} spoofed old: {text}");
            }
        }

        // Malformed JSON and empty settings must fail closed.
        for bad in ["", "   ", "{}", "\u{feff}{}", "{ not valid json"] {
            for tool in 0..3 {
                assert!(!has_skylight_entry(bad, tool, false), "tool {tool} bad: {bad}");
                assert!(!has_skylight_entry(bad, tool, true), "tool {tool} bad old: {bad}");
            }
        }
    }

    #[test]
    fn startup_renew_preserves_previously_authorized_commands_policy() {
        let dir = std::env::temp_dir().join(format!("skylight-renew-policy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hooks.json");

        // User previously authorized tool 2 with commands = true (ask before run_command).
        write(&file, Some("C:/old/skylight-hook.exe"), 2, ASKED).unwrap();
        assert_eq!(installed_commands_in(&fs::read_to_string(&file).unwrap()), Some(true));

        // Even if settings.txt was externally edited to third_ai_tool_commands = no
        // while Skylight was closed, renew_at must preserve commands = true.
        let changed = renew_at(&file, "C:/new/skylight-hook.exe", 2, NONE, |_| Ok(())).unwrap();
        assert!(changed);
        let after = fs::read_to_string(&file).unwrap();
        assert_eq!(installed_commands_in(&after), Some(true));
        assert!(after.contains("C:/new/skylight-hook.exe"));
        assert!(!renew_at(&file, "C:/new/skylight-hook.exe", 2, NONE, |_| Ok(())).unwrap());

        // Same invariant in reverse: authorized commands = false must not become true.
        write(&file, Some("C:/new/skylight-hook.exe"), 2, NONE).unwrap();
        assert_eq!(installed_commands_in(&fs::read_to_string(&file).unwrap()), Some(false));
        assert!(!renew_at(&file, "C:/new/skylight-hook.exe", 2, ASKED, |_| Ok(())).unwrap());
        assert_eq!(installed_commands_in(&fs::read_to_string(&file).unwrap()), Some(false));

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tool_is_not_pointed_at_a_hook_program_that_could_not_be_placed() {
        let dir = std::env::temp_dir().join(format!("skylight-renew-place-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        write(&file, Some("C:/old/skylight-hook.exe"), 0, NONE).unwrap();
        let before = fs::read_to_string(&file).unwrap();

        assert!(renew_at(&file, "C:/new/skylight-hook.exe", 0, NONE, |_| Err(io::Error::other("disk full"))).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), before);

        // The next start still sees that there is something to do.
        let mut told = None;
        assert!(renew_at(&file, "C:/new/skylight-hook.exe", 0, NONE, |current| { told = Some(current); Ok(()) }).unwrap());
        assert_eq!(told, Some(false));
        assert!(fs::read_to_string(&file).unwrap().contains("C:/new/skylight-hook.exe"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn startup_renew_fails_closed_when_command_policy_is_missing_or_unrecognized() {
        let dir = std::env::temp_dir().join(format!("skylight-renew-closed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hooks.json");

        // Case 1: valid skylight entry present, but PreToolUse is missing.
        // Even if settings.txt requests third_ai_tool_commands = yes, renew_at must fail closed.
        let missing_pre_tool_use = json!({
            "skylight": {
                "PreInvocation": [{ "type": "command", "command": "C:/old/skylight-hook.exe event 2", "timeout": 5 }]
            }
        });
        fs::write(&file, serde_json::to_string_pretty(&missing_pre_tool_use).unwrap()).unwrap();
        assert!(has_skylight_entry(&fs::read_to_string(&file).unwrap(), 2, true));
        assert_eq!(installed_commands_in(&fs::read_to_string(&file).unwrap()), None);
        assert!(renew_at(&file, "C:/new/skylight-hook.exe", 2, ASKED, |_| Ok(())).unwrap());
        assert_eq!(installed_commands_in(&fs::read_to_string(&file).unwrap()), Some(false));

        // Case 2: PreToolUse exists with an unrecognized matcher.
        let unrecognized = json!({
            "skylight": {
                "PreToolUse": [{
                    "matcher": "^custom_tool$",
                    "hooks": [{ "type": "command", "command": "C:/old/skylight-hook.exe ask 2", "timeout": 300 }]
                }]
            }
        });
        fs::write(&file, serde_json::to_string_pretty(&unrecognized).unwrap()).unwrap();
        assert_eq!(installed_commands_in(&fs::read_to_string(&file).unwrap()), None);
        assert!(renew_at(&file, "C:/new/skylight-hook.exe", 2, ASKED, |_| Ok(())).unwrap());
        assert_eq!(installed_commands_in(&fs::read_to_string(&file).unwrap()), Some(false));

        // Case 3: malformed JSON fails safely without overwriting the file.
        let broken = "{ // broken";
        fs::write(&file, broken).unwrap();
        assert!(renew_at(&file, "C:/new/skylight-hook.exe", 2, ASKED, |_| Ok(())).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), broken);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn remove_preserves_unrelated_user_keys_inside_skylight_object() {
        let mut all = object(json!({
            "skylight": {
                "custom_note": "keep me",
                "PreInvocation": [{ "type": "command", "command": "my-own-hook" }]
            }
        }));
        add(&mut all, "C:/x/skylight-hook.exe", 2, NONE).unwrap();
        remove(&mut all);
        assert_eq!(all[OURS]["custom_note"], "keep me");
        assert!(all[OURS].get("PreToolUse").is_none());
        assert!(all[OURS].get("Stop").is_none());
    }

    #[test]
    fn remove_prunes_mixed_hook_groups_without_touching_user_hooks() {
        // Tool 0/1: mixed group with matcher + metadata, plus legacy island-hook
        // and malformed/empty group entries that must be preserved untouched.
        let mut tool01 = object(json!({
            "hooks": {
                "PreToolUse": [
                    {
                        "matcher": "^Bash$",
                        "note": "keep-meta",
                        "hooks": [
                            { "type": "command", "command": "C:/x/skylight-hook.exe", "args": ["ask"] },
                            { "type": "command", "command": "my-user-hook" }
                        ]
                    },
                    {
                        "matcher": "^Edit$",
                        "hooks": [
                            { "type": "command", "command": "/usr/local/bin/island-hook ask 1" },
                            { "type": "command", "command": "my-other-hook" }
                        ]
                    },
                    {
                        "matcher": "^OnlyOurs$",
                        "hooks": [
                            { "type": "command", "command": "C:/x/skylight-hook.exe", "args": ["event"] }
                        ]
                    },
                    { "matcher": "^Empty$", "hooks": [] },
                    { "matcher": "^Malformed$", "hooks": "not-an-array" },
                    "raw-string-entry"
                ]
            }
        }));
        assert!(has_skylight_entry(&serde_json::to_string(&tool01).unwrap(), 0, false));
        assert!(has_skylight_entry(&serde_json::to_string(&tool01).unwrap(), 1, true));

        remove(&mut tool01);
        let text01 = serde_json::to_string(&tool01).unwrap();
        assert!(!has_skylight_entry(&text01, 0, false));
        assert!(!has_skylight_entry(&text01, 0, true));
        assert!(!has_skylight_entry(&text01, 1, false));
        assert!(!has_skylight_entry(&text01, 1, true));

        let groups01 = tool01["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(groups01.len(), 5);
        assert_eq!(groups01[0]["matcher"], "^Bash$");
        assert_eq!(groups01[0]["note"], "keep-meta");
        assert_eq!(groups01[0]["hooks"], json!([{ "type": "command", "command": "my-user-hook" }]));
        assert_eq!(groups01[1]["matcher"], "^Edit$");
        assert_eq!(groups01[1]["hooks"], json!([{ "type": "command", "command": "my-other-hook" }]));
        assert_eq!(groups01[2], json!({ "matcher": "^Empty$", "hooks": [] }));
        assert_eq!(groups01[3], json!({ "matcher": "^Malformed$", "hooks": "not-an-array" }));
        assert_eq!(groups01[4], json!("raw-string-entry"));

        // Tool 2: mixed PreToolUse group inside "skylight" object.
        let mut tool2 = object(json!({
            "skylight": {
                "custom": "keep",
                "PreToolUse": [
                    {
                        "matcher": "^(ask_question|run_command)$",
                        "note": "keep-tool2-meta",
                        "hooks": [
                            { "type": "command", "command": "C:/x/skylight-hook.exe ask 2", "timeout": 300 },
                            { "type": "command", "command": "my-tool2-hook" }
                        ]
                    },
                    {
                        "matcher": "^ask_question$",
                        "hooks": [
                            { "type": "command", "command": "/opt/island-hook ask 2", "timeout": 300 }
                        ]
                    }
                ]
            }
        }));
        assert!(has_skylight_entry(&serde_json::to_string(&tool2).unwrap(), 2, false));
        remove(&mut tool2);
        let text2 = serde_json::to_string(&tool2).unwrap();
        assert!(!has_skylight_entry(&text2, 2, false));
        assert!(!has_skylight_entry(&text2, 2, true));
        assert_eq!(tool2[OURS]["custom"], "keep");
        let groups2 = tool2[OURS]["PreToolUse"].as_array().unwrap();
        assert_eq!(groups2.len(), 1);
        assert_eq!(groups2[0]["matcher"], "^(ask_question|run_command)$");
        assert_eq!(groups2[0]["note"], "keep-tool2-meta");
        assert_eq!(groups2[0]["hooks"], json!([{ "type": "command", "command": "my-tool2-hook" }]));
    }

    #[test]
    fn cursor_hooks_are_added_beside_the_users_own() {
        let mine = object(json!({
            "version": 1,
            "hooks": {
                "stop": [{ "command": "my-own", "timeout": 10 }],
                "preToolUse": [{ "command": "my-check", "matcher": "Shell" }]
            }
        }));
        let mut all = mine.clone();
        add(&mut all, "C:/a b/skylight-hook.exe", 4, STEPPED).unwrap();
        assert_eq!(all["version"], 1);
        assert_eq!(all["hooks"]["stop"].as_array().unwrap().len(), 2);
        assert_eq!(all["hooks"]["stop"][0]["command"], "my-own");
        assert!(all["hooks"]["postToolUse"].as_array().unwrap().iter().any(|e| e["command"].as_str().unwrap().contains("step 4")));
        assert!(!all["hooks"]["preToolUse"].as_array().unwrap().iter().any(|e| e["command"].as_str().is_some_and(|c| c.contains("step 4"))));
        assert!(!Value::Object(all.clone()).to_string().contains("ask 4"));
        let text = serde_json::to_string(&all).unwrap();
        assert!(has_skylight_entry(&text, 4, false));
        remove(&mut all);
        assert_eq!(all, mine);

        add(&mut all, "C:/x/skylight-hook.exe", 4, CURSOR_ASKED).unwrap();
        assert_eq!(cursor_commands_in(&Value::Object(all.clone()).to_string()), Some(true));
        let pre = all["hooks"]["preToolUse"].as_array().unwrap();
        assert!(pre.iter().any(|e| e["command"].as_str().is_some_and(|c| c.contains("ask 4"))));
        remove(&mut all);
        add(&mut all, "C:/x/skylight-hook.exe", 4, NONE).unwrap();
        assert_eq!(cursor_commands_in(&Value::Object(all.clone()).to_string()), Some(false));
    }

    #[test]
    fn quoted_hook_paths_keep_their_mode() {
        assert_eq!(command_mode(r#""C:/a b/skylight-hook.exe" ask 4"#), Some("ask"));
        assert_eq!(command_mode("C:/x/skylight-hook.exe step 4"), Some("step"));
        assert_eq!(command_mode(r#""C:/a b/skylight-hook.exe" reply 5"#), Some("reply"));
    }

    #[test]
    fn grok_home_overrides_the_default_folder() {
        let home = home();
        assert_eq!(grok_folder_from(None), home.join(GROK));
        assert_eq!(grok_folder_from(Some(std::ffi::OsStr::new(""))), home.join(GROK));
        assert_eq!(grok_folder_from(Some(std::ffi::OsStr::new("/custom/grok"))), PathBuf::from("/custom/grok"));
    }

    #[test]
    fn disconnecting_cursor_removes_a_file_that_only_held_our_hooks() {
        let dir = std::env::temp_dir().join(format!("skylight-cursor-orphan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hooks.json");
        write(&file, Some("C:/x/skylight-hook.exe"), 4, NONE).unwrap();
        assert!(file.exists());
        write(&file, None, 4, NONE).unwrap();
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cursor_file_keeps_a_copy_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("skylight-cursor-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hooks.json");
        let mine = "{\n  \"version\": 1,\n  \"hooks\": { \"stop\": [{ \"command\": \"my-own\" }] }\n}\n";
        fs::write(&file, mine).unwrap();
        write(&file, Some("C:/x/skylight-hook.exe"), 4, STEPPED).unwrap();
        let now = fs::read_to_string(&file).unwrap();
        assert!(has_skylight_entry(&now, 4, false));
        assert!(now.contains("my-own"));
        assert_eq!(fs::read_to_string(dir.join("hooks.json.before-skylight")).unwrap(), mine);
        // Installed ask policy survives a renew that asks for commands off.
        write(&file, Some("C:/x/skylight-hook.exe"), 4, CURSOR_ASKED).unwrap();
        assert_eq!(cursor_commands_in(&fs::read_to_string(&file).unwrap()), Some(true));
        assert!(renew_at(&file, "C:/new/skylight-hook.exe", 4, NONE, |_| Ok(())).unwrap());
        assert_eq!(cursor_commands_in(&fs::read_to_string(&file).unwrap()), Some(true));
        write(&file, None, 4, NONE).unwrap();
        let after: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(after["hooks"]["stop"][0]["command"], "my-own");
        assert!(!has_skylight_entry(&fs::read_to_string(&file).unwrap(), 4, true));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn grok_uses_a_file_of_its_own() {
        let dir = std::env::temp_dir().join(format!("skylight-grok-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("hooks/skylight.json");
        write(&file, None, 5, STEPPED).unwrap();
        assert!(!dir.exists());

        write(&file, Some("C:/a b/skylight-hook.exe"), 5, STEPPED).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(has_skylight_entry(&text, 5, false) && has_skylight_entry(&text, 5, true));
        assert!(text.contains("event 5") && text.contains("step 5") && text.contains("reply 5"));
        assert!(!text.contains("ask 5"));
        assert_eq!(grok_commands_in(&text), Some(false));
        assert!(!renew_at(&file, "C:/a b/skylight-hook.exe", 5, STEPPED, |_| Ok(())).unwrap());

        write(&file, Some("C:/a b/skylight-hook.exe"), 5, GROK_ASKED).unwrap();
        let asked = fs::read_to_string(&file).unwrap();
        assert!(asked.contains("ask 5"));
        assert_eq!(grok_commands_in(&asked), Some(true));
        assert!(renew_at(&file, "C:/new/skylight-hook.exe", 5, NONE, |_| Ok(())).unwrap());
        assert_eq!(grok_commands_in(&fs::read_to_string(&file).unwrap()), Some(true));

        write(&file, None, 5, NONE).unwrap();
        assert!(!file.exists() && file.parent().unwrap().exists());

        let mine = "{\n  \"hooks\": { \"Stop\": [{ \"hooks\": [{ \"type\": \"command\", \"command\": \"my-own\" }] }] }\n}\n";
        fs::write(&file, mine).unwrap();
        assert!(!has_skylight_entry(mine, 5, true));
        assert!(write(&file, Some("x/skylight-hook"), 5, NONE).is_err());
        write(&file, None, 5, NONE).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), mine);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cursor_and_grok_entries_are_structural() {
        let mut cursor = Map::new();
        add(&mut cursor, "C:/x/skylight-hook.exe", 4, NONE).unwrap();
        let text = serde_json::to_string(&cursor).unwrap();
        assert!(has_skylight_entry(&text, 4, false));
        let spoof = json!({ "hooks": { "stop": [{ "command": "echo skylight-hook" }] } }).to_string();
        assert!(!has_skylight_entry(&spoof, 4, false));

        let mut grok = Map::new();
        add(&mut grok, "/usr/local/bin/island-hook", 5, NONE).unwrap();
        let old = serde_json::to_string(&grok).unwrap();
        assert!(!has_skylight_entry(&old, 5, false));
        assert!(has_skylight_entry(&old, 5, true));
    }
}
