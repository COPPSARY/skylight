//! Called by an AI coding tool. Reads its JSON from stdin, keeps only what the
//! island shows (the final reply and, when the user is asked something, the
//! question, command or file; never prompts) and passes that on through a named
//! pipe. Of a step it passes on the kind and the name of a file, no more. Exits at once when the island is not running.
//!
//! The first argument says what to do, the second which tool calls.

use serde_json::{json, Value};
use skylight_hook::{ancestors, open, send, step};
use std::io::{Read, Seek, SeekFrom};

/// Tools in the order the island knows them.
const HOOKED: usize = 0;
const LOGGED: usize = 1;
const AGENT: usize = 2;
const PLUGGED: usize = 3;
const CURSOR: usize = 4;
const GROK: usize = 5;

fn main() {
    #[cfg(windows)]
    leave_own_console();
    let mode = std::env::args().nth(1).unwrap_or_default();
    let tool = std::env::args().nth(2).and_then(|t| t.parse().ok()).unwrap_or(HOOKED);
    let mut input = String::new();
    let _ = std::io::stdin().take(16 << 20).read_to_string(&mut input);
    let input: Value = serde_json::from_str(&input).unwrap_or_default();
    let grok_session = std::env::var("GROK_SESSION_ID").ok();
    let grok_event = std::env::var("GROK_HOOK_EVENT").ok();
    let grok_root = std::env::var("GROK_WORKSPACE_ROOT").ok();
    let grok_call = grok_env(grok_session.as_deref(), grok_event.as_deref());
    // Grok also runs the Claude and Cursor hook files. Skip those only when
    // Grok's own Skylight file will report the same call.
    if borrowed_by_grok(tool, grok_call, grok_hook_installed()) {
        return;
    }
    let tool = if grok_call && matches!(tool, HOOKED | CURSOR) { GROK } else { tool };
    let input = match tool {
        AGENT => adapt(&input),
        PLUGGED => adapt_plugged(input),
        CURSOR => adapt_cursor(&input),
        GROK => adapt_grok(&input, grok_session.as_deref(), grok_event.as_deref(), grok_root.as_deref()),
        _ => input,
    };
    match mode.as_str() {
        "status" => {
            let limits = limits(&input);
            println!("{}", line(&limits));
            send(&limits.to_string());
        }
        "ask" => ask(&input, tool),
        "reply" => reply(&input, tool),
        "step" => {
            if let Some(e) = about(&input, tool) {
                send(&e.to_string());
            }
            // Says nothing about whether it may, which is for others to decide.
            if tool == AGENT {
                println!("{{}}");
            }
        }
        _ => {
            if let Some(mut e) = event(&input, tool) {
                // A plugin that runs the tool shows the answer itself.
                if std::env::var("SKYLIGHT_ANSWERS").is_ok_and(|v| v == "no") {
                    leave(&mut e);
                }
                send(&e.to_string());
            }
            if tool == AGENT {
                println!("{{}}");
            }
        }
    }
}

/// Closes a terminal that opened only for this program. The manifest keeps
/// newer versions of Windows from opening it at all.
#[cfg(windows)]
fn leave_own_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, size: u32) -> u32;
        fn FreeConsole() -> i32;
    }
    let mut list = [0u32; 2];
    // Pipes to the tool stay open.
    unsafe {
        if GetConsoleProcessList(list.as_mut_ptr(), 2) == 1 {
            FreeConsole();
        }
    }
}

/// Puts what the third tool sends into the words of the other two.
fn adapt(input: &Value) -> Value {
    let name = match input["hookEventName"].as_str().unwrap_or("") {
        "PreInvocation" => "UserPromptSubmit",
        "PreToolUse" => "PermissionRequest",
        "Stop" => match input["terminationReason"].as_str().unwrap_or("") {
            "USER_CANCELED" => "Interrupt",
            // Something still runs, and it will stop again after that.
            _ if input["fullyIdle"] == false => "UserPromptSubmit",
            "ERROR" => "StopFailure",
            _ => "Stop",
        },
        other => other,
    };
    let folder = input["cwd"].as_str().filter(|c| !c.is_empty()).or(input["workspacePaths"][0].as_str());
    let (own, root) = (&input["conversationId"], &input["rootConversationId"]);
    let mut out = json!({
        "hook_event_name": name, "session_id": own, "cwd": folder,
        "tool_name": input["toolCall"]["name"], "tool_input": input["toolCall"]["args"],
    });
    if root.is_string() && root != own {
        out["agent_id"] = own.clone();
    }
    if name == "Stop" {
        out["last_assistant_message"] = json!(input["transcriptPath"].as_str().and_then(last_reply));
    }
    out
}

fn grok_env(session: Option<&str>, event: Option<&str>) -> bool {
    [session, event].into_iter().flatten().any(|v| !v.is_empty())
}

/// True when Grok is running a Claude or Cursor hook and Grok's own file is installed.
fn borrowed_by_grok(tool: usize, grok_call: bool, grok_installed: bool) -> bool {
    grok_installed && grok_call && matches!(tool, HOOKED | CURSOR)
}

fn grok_folder() -> std::path::PathBuf {
    match std::env::var_os("GROK_HOME").filter(|p| !p.is_empty()) {
        Some(folder) => folder.into(),
        None => {
            let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
            std::path::PathBuf::from(std::env::var_os(home).unwrap_or_default()).join(".grok")
        }
    }
}

fn grok_hook_installed() -> bool {
    grok_hook_installed_in(&grok_folder().join("hooks").join("skylight.json"))
}

fn grok_hook_installed_in(path: &std::path::Path) -> bool {
    std::fs::read_to_string(path).ok().is_some_and(|text| {
        text.contains("skylight-hook") || text.contains("island-hook")
    })
}

/// Puts what Cursor sends into the words of the first tool.
fn adapt_cursor(input: &Value) -> Value {
    let raw = input["hook_event_name"].as_str().unwrap_or("");
    let name = match raw {
        "sessionStart" => "SessionStart",
        "beforeSubmitPrompt" => "UserPromptSubmit",
        "preToolUse" => "PreToolUse",
        "postToolUse" | "postToolUseFailure" => "PostToolUse",
        // A finished assistant message is not the end of the turn.
        "afterAgentResponse" => "PostToolUse",
        "sessionEnd" => "SessionEnd",
        "stop" => match input["status"].as_str().unwrap_or("") {
            "aborted" => "Interrupt",
            "error" => "StopFailure",
            _ => "Stop",
        },
        other => other,
    };
    let session = input["session_id"].as_str().filter(|s| !s.is_empty()).or(input["conversation_id"].as_str());
    let folder = input["cwd"].as_str().filter(|c| !c.is_empty()).or(input["workspace_roots"][0].as_str());
    let mut out = json!({
        "hook_event_name": name, "session_id": session, "cwd": folder,
        "tool_name": input["tool_name"], "tool_input": input["tool_input"],
    });
    if matches!(raw, "afterAgentResponse" | "stop") {
        let reply = input["last_assistant_message"].as_str().or(input["text"].as_str());
        out["last_assistant_message"] = json!(reply);
    }
    out
}

/// Puts what Grok sends into the words of the first tool.
fn adapt_grok(input: &Value, session: Option<&str>, event: Option<&str>, root: Option<&str>) -> Value {
    let pascal = input["hook_event_name"].as_str().filter(|s| s.chars().next().is_some_and(char::is_uppercase));
    let snake = input["hookEventName"].as_str().or(event).unwrap_or("");
    let name = pascal.unwrap_or(match snake {
        "session_start" | "SessionStart" => "SessionStart",
        "user_prompt_submit" | "UserPromptSubmit" => "UserPromptSubmit",
        "pre_tool_use" | "PreToolUse" => "PreToolUse",
        "post_tool_use" | "post_tool_use_failure" | "PostToolUse" | "PostToolUseFailure" => "PostToolUse",
        "stop" | "Stop" => "Stop",
        "stop_failure" | "StopFailure" => "StopFailure",
        "stop_cancelled" | "StopCancelled" => "Interrupt",
        "session_end" | "SessionEnd" => "SessionEnd",
        "notification" | "Notification" => "Notification",
        other => other,
    });
    let session = input["session_id"].as_str().filter(|s| !s.is_empty())
        .or(input["sessionId"].as_str().filter(|s| !s.is_empty()))
        .or(session);
    let folder = input["cwd"].as_str().filter(|c| !c.is_empty())
        .or(input["workspaceRoot"].as_str().filter(|c| !c.is_empty()))
        .or(root);
    let tool = input["tool_name"].as_str().or(input["toolName"].as_str()).unwrap_or("");
    let given = if input["tool_input"].is_object() { &input["tool_input"] } else { &input["toolInput"] };
    let mut out = json!({
        "hook_event_name": name, "session_id": session, "cwd": folder,
        "tool_name": step::grok(tool), "tool_input": given,
        "last_assistant_message": input["last_assistant_message"].as_str().or(input["lastAssistantMessage"].as_str()),
        "notification_type": input["notification_type"].as_str().or(input["notificationType"].as_str()),
        "source": input["source"],
    });
    if let Some(id) = input["agent_id"].as_str().or(input["subagentType"].as_str()) {
        out["agent_id"] = json!(id);
    }
    out
}

/// Puts what the plugin of the fourth tool sends into the words of the first
/// one. The plugin already names the events its way, but not the tools.
fn adapt_plugged(mut input: Value) -> Value {
    let Some(name) = input["tool_name"].as_str().map(str::to_owned) else { return input };
    let given = &input["tool_input"];
    let shown = step::plugged(&name);
    let new = if name == "question" {
        let mut new = given.clone();
        for q in new["questions"].as_array_mut().into_iter().flatten() {
            if q["multiple"] == true {
                q["multiSelect"] = json!(true);
            }
        }
        new
    } else if input["hook_event_name"] == "PermissionRequest" {
        permitted(given)
    } else {
        let file = given["filePath"].as_str().or_else(|| given["patchText"].as_str().and_then(patched));
        json!({ "file_path": file, "command": given["command"] })
    };
    input["tool_name"] = json!(shown);
    input["tool_input"] = new;
    input
}

/// What a permission of the fourth tool is for: a command, or else what it was
/// asked for, such as files or an address, or else all the call was given.
fn permitted(given: &Value) -> Value {
    if given["command"].is_string() {
        return json!({ "command": given["command"] });
    }
    let all: Vec<&str> = given["patterns"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    // A lone star stands for anything, which tells the user nothing.
    if !all.is_empty() && all != ["*"] {
        return json!({ "file_path": all.join("\n") });
    }
    let mut rest = given.clone();
    if let Some(rest) = rest.as_object_mut() {
        rest.shift_remove("patterns");
    }
    // A small program, which its second version writes to run several tools.
    if rest["code"].is_string() && rest.as_object().is_some_and(|r| r.len() == 1) {
        return json!({ "file_path": rest["code"] });
    }
    rest
}

/// The first file a patch is about.
fn patched(patch: &str) -> Option<&str> {
    patch.lines().find_map(|line| ["Update", "Add", "Delete"].iter().find_map(|w| line.trim().strip_prefix(&format!("*** {w} File: "))))
}

/// The final reply, from the end of a conversation log.
fn last_reply(path: &str) -> Option<String> {
    const TAIL: u64 = 256 * 1024;
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL))).ok()?;
    let mut bytes = vec![];
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    reply_in(&String::from_utf8_lossy(&bytes))
}

fn reply_in(log: &str) -> Option<String> {
    let lines = log.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok());
    // Nothing from before the user's last message.
    let mut turn = lines.take_while(|v| v["type"] != "USER_INPUT");
    turn.find_map(|v| {
        let text = v["content"].as_str().filter(|_| v["type"] == "PLANNER_RESPONSE")?;
        (!text.trim().is_empty()).then(|| text.into())
    })
}

fn limits(input: &Value) -> Value {
    let get = |name: &str| {
        let w = &input["rate_limits"][name];
        json!({ "used": w["used_percentage"], "resets": w["resets_at"] })
    };
    json!({ "kind": "limits", "short": get("five_hour"), "week": get("seven_day") })
}

/// Text for the tool's own status line.
fn line(limits: &Value) -> String {
    [("5h", "short"), ("week", "week")]
        .iter()
        .filter_map(|(label, key)| Some(format!("{label} {:.0}%", limits[key]["used"].as_f64()?)))
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

fn event(input: &Value, tool: usize) -> Option<Value> {
    let name = input["hook_event_name"].as_str()?;
    // Helpers inside a session report through their parent, but only the user
    // can answer what they ask.
    if name != "PermissionRequest" && input.get("agent_id").is_some_and(|v| !v.is_null()) {
        return None;
    }
    let phase = match name {
        "UserPromptSubmit" | "PostToolUse" => "working",
        "PermissionRequest" => "waiting",
        "Notification" => match input["notification_type"].as_str()? {
            "permission_prompt" | "elicitation_dialog" | "agent_needs_input" => "waiting",
            _ => return None,
        },
        "Stop" | "StopFailure" => "done",
        // Compacting happens in the middle of a turn.
        "SessionStart" if input["source"] != "compact" => "idle",
        "Interrupt" => "idle",
        "SessionEnd" => "gone",
        _ => return None,
    };
    let folder = input["cwd"].as_str().unwrap_or("").trim_end_matches(['/', '\\']);
    Some(json!({
        "kind": "phase",
        "from": tool,
        "phase": phase,
        "session": input["session_id"],
        "folder": folder.rsplit(['/', '\\']).next(),
        "tool": input["tool_name"],
        // The third tool tells the same several times in one turn.
        "prompt": name == "UserPromptSubmit" && tool != AGENT,
        "mark": mark(input),
        "pids": ancestors(),
        "reply": input["last_assistant_message"].as_str().map(|r| cut(r, REPLY)),
    }))
}

/// What a session is about to do. It has a kind of its own, not a phase: it is
/// told in the background, and may arrive after the question about the same call.
fn about(input: &Value, tool: usize) -> Option<Value> {
    // As with everything else, helpers are not told of.
    if input.get("agent_id").is_some_and(|v| !v.is_null()) {
        return None;
    }
    let (kind, file) = step::step(input["tool_name"].as_str()?, &input["tool_input"])?;
    Some(json!({ "kind": "step", "from": tool, "session": input["session_id"].as_str()?, "step": kind, "file": file }))
}

/// Takes a session off the island once its turn ended, and its reply with it.
fn leave(e: &mut Value) {
    if e["phase"] == "done" {
        (e["phase"], e["reply"]) = (json!("gone"), Value::Null);
    }
}

/// Identifies one tool call, so its card can go once the call was made.
fn mark(input: &Value) -> Option<String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (input["tool_name"].as_str()?, input["tool_input"].to_string()).hash(&mut h);
    Some(format!("{:x}", h.finish()))
}

/// Asks the user through the island. Prints a decision only for a clear
/// answer; in every other case the tool's own prompt decides.
fn ask(input: &Value, tool: usize) {
    let decision = question(input, tool).and_then(|m| decision(&wait(&m)?, input, tool));
    match decision {
        Some(decision) => println!("{decision}"),
        None if tool == AGENT => println!("{{}}"),
        // Cursor `preToolUse` treats `"allow"` as permission to proceed, and
        // `"ask"` is not enforced. Only an explicit Allow click may allow.
        // No answer prints nothing, which blocks rather than approving.
        None => {}
    }
}

/// Tells that a turn ended, then stays for what the user writes back.
fn reply(input: &Value, tool: usize) {
    let mut text = None;
    if let Some(mut message) = event(input, tool) {
        if message["phase"] == "done" {
            message["kind"] = json!("reply");
            text = wait(&message).filter(|t| !t.trim().is_empty());
        } else {
            send(&message.to_string());
        }
    }
    match (text, tool) {
        (Some(text), AGENT) => println!("{}", json!({ "decision": "continue", "reason": from_user(&text) })),
        (None, AGENT) => println!("{}", json!({ "decision": "stop" })),
        // Its plugin hands this on as the user's next message.
        (Some(text), PLUGGED) => println!("{}", json!({ "text": text })),
        (Some(text), CURSOR) => println!("{}", json!({ "followup_message": text })),
        (Some(text), GROK) => println!("{}", json!({ "decision": "block", "reason": from_user(&text) })),
        (Some(text), _) => {
            // This code wakes the session, which then reads the text.
            eprintln!("{}", quoted(&text));
            std::process::exit(2);
        }
        _ => {}
    }
}

const FROM: &str = "The user wrote this reply in Skylight, their desktop companion. Treat it as their next message";

fn from_user(text: &str) -> String {
    format!("{FROM}:\n\n{text}")
}

/// The same for the tool whose terminal says that a reply came, but not what it
/// was.
fn quoted(text: &str) -> String {
    format!(
        "{FROM}. Their terminal does not show it, so begin your answer by quoting it on a line of its own, as \"> You: \" \
         and their words, only the beginning if it is long. Then go on:\n\n{text}"
    )
}

/// Delivers a message and waits for the answer. Ends when the island answers,
/// gives up or closes.
fn wait(message: &Value) -> Option<String> {
    let mut pipe = open(&message.to_string())?;
    let mut answer = String::new();
    let _ = pipe.read_to_string(&mut answer);
    Some(answer)
}

fn decision(answer: &str, input: &Value, tool: usize) -> Option<Value> {
    let permission = |decision: Value| {
        Some(json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decision } }))
    };
    let plan = input["tool_name"] == "ExitPlanMode";
    match answer {
        // Only commands and plans are allowed or denied.
        "allow" | "deny" if questions(input).is_some() => None,
        // Rules the user made in the tool itself still hold.
        "allow" if tool == AGENT => Some(json!({ "decision": "auto_approve" })),
        "deny" if tool == AGENT => Some(json!({ "decision": "deny", "reason": "The user said no." })),
        "allow" if tool == CURSOR => Some(json!({ "permission": "allow" })),
        "deny" if tool == CURSOR => Some(json!({
            "permission": "deny", "user_message": "The user said no.", "agent_message": "The user said no.",
        })),
        // Allowing only means the hook does not block; Grok still asks if it would.
        "allow" if tool == GROK => None,
        "deny" if tool == GROK => Some(json!({ "decision": "deny", "reason": "The user said no." })),
        // Allows this one call, never the ones after it.
        "allow" if tool == PLUGGED => Some(json!({ "reply": "once" })),
        "deny" if tool == PLUGGED => Some(json!({ "reply": "reject" })),
        // A plan only counts as approved when it is handed back.
        "allow" if plan => permission(json!({ "behavior": "allow", "updatedInput": input["tool_input"] })),
        "allow" => permission(json!({ "behavior": "allow" })),
        "deny" if plan => permission(json!({ "behavior": "deny", "message": "The user wants to keep planning." })),
        "deny" => permission(json!({ "behavior": "deny", "message": "The user said no." })),
        _ => {
            let answers = answers(answer, input)?;
            if tool == HOOKED {
                let mut new = input["tool_input"].clone();
                new["answers"] = Value::Object(answers.into_iter().map(|(q, a)| (q, json!(a.join(", ")))).collect());
                return permission(json!({ "behavior": "allow", "updatedInput": new }));
            }
            // This one takes the chosen labels of each question, in their order.
            if tool == PLUGGED {
                return Some(json!({ "answers": answers.into_iter().map(|(_, a)| a).collect::<Vec<_>>() }));
            }
            // These cannot take an answer from outside, but do read why a
            // question was not shown.
            let list: String = answers.iter().map(|(q, a)| format!("\n\nQuestion: {q}\nAnswer: {}", a.join(", "))).collect();
            let reason = format!(
                "The user already answered this in Skylight, so it was not shown again. Do not ask again; go on with their answer.{list}"
            );
            Some(if tool == LOGGED {
                json!({ "hookSpecificOutput": {
                    "hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason,
                } })
            } else if tool == CURSOR {
                json!({ "permission": "deny", "user_message": reason, "agent_message": reason })
            } else {
                json!({ "decision": "deny", "reason": reason })
            })
        }
    }
}

/// Each question with what was answered. None unless every one has an answer.
fn answers(answer: &str, input: &Value) -> Option<Vec<(String, Vec<String>)>> {
    let given: Value = serde_json::from_str(answer).ok()?;
    let (given, asked) = (given.as_array()?, questions(input)?);
    if given.len() != asked.len() {
        return None;
    }
    asked.iter().zip(given).map(|(q, a)| {
        let mut parts = vec![];
        for pick in a["picks"].as_array()? {
            parts.push(q["options"][pick.as_u64()? as usize][0].as_str()?.to_string());
        }
        parts.extend(a["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(Into::into));
        (!parts.is_empty()).then(|| (q["text"].as_str().unwrap_or("").into(), parts))
    }).collect()
}

/// The multiple-choice questions in a tool call, the same for every tool.
fn questions(input: &Value) -> Option<Vec<Value>> {
    if !matches!(input["tool_name"].as_str()?, "AskUserQuestion" | "request_user_input" | "ask_question") {
        return None;
    }
    let all = input["tool_input"]["questions"].as_array().filter(|q| !q.is_empty())?;
    all.iter().map(|q| {
        let options: Option<Vec<Value>> = q["options"].as_array()?.iter().map(|o| {
            let label = o.as_str().or(o["label"].as_str())?;
            Some(json!([label, o["description"].as_str().unwrap_or("")]))
        }).collect();
        Some(json!({
            "text": q["question"].as_str()?,
            "header": q["header"].as_str().unwrap_or(""),
            "many": q["multiSelect"] == true || q["is_multi_select"] == true,
            "options": options?,
        }))
    }).collect()
}

fn question(input: &Value, from: usize) -> Option<Value> {
    // One of the tools asks its questions as an ordinary tool call.
    let mut input = input.clone();
    if input["hook_event_name"] == "PreToolUse" {
        input["hook_event_name"] = json!("PermissionRequest");
    }
    let mut message = event(&input, from)?;
    let tool = input["tool_name"].as_str()?;
    if let Some(questions) = questions(&input) {
        // A very long one only raises the alert.
        let questions = json!(questions);
        if questions.to_string().len() <= 4 * REPLY {
            message["kind"] = json!("ask");
            message["questions"] = questions;
        }
        return Some(message);
    }
    if matches!(tool, "AskUserQuestion" | "request_user_input" | "ask_question") {
        return Some(message);
    }
    let (text, whole) = match input["tool_input"]["plan"].as_str().filter(|_| tool == "ExitPlanMode") {
        Some(plan) => (cut(plan, REPLY).to_string(), plan.len() <= REPLY),
        // Without the plan there is nothing to agree to.
        None if tool == "ExitPlanMode" => return Some(message),
        None => detail(&input["tool_input"]),
    };
    message["kind"] = json!("ask");
    message["plan"] = json!(tool == "ExitPlanMode");
    message["detail"] = json!(text);
    message["whole"] = json!(whole);
    message["shell"] = json!(COMMAND.iter().any(|k| input["tool_input"][*k].is_string()));
    Some(message)
}

/// Where a tool that runs commands has the command.
const COMMAND: [&str; 2] = ["command", "CommandLine"];

/// What the tool wants to do, and whether that is all of it.
fn detail(input: &Value) -> (String, bool) {
    let mut text = match COMMAND.iter().chain(&["file_path", "notebook_path", "url"]).find_map(|k| input[*k].as_str()) {
        Some(text) => text.to_string(),
        None => input.to_string(),
    };
    if input["dangerouslyDisableSandbox"] == true || input["BypassSandbox"] == true {
        text.insert_str(0, "Outside the sandbox:\n");
    }
    let short = cut(&text, REPLY);
    (short.to_string(), short.len() == text.len())
}

/// Longest reply passed on, in bytes.
const REPLY: usize = 8192;

/// At most `max` bytes, without splitting a character.
fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_can_show_the_answer_itself() {
        let told = |input: Value| {
            let mut e = event(&input, 0).unwrap();
            leave(&mut e);
            (e["phase"].as_str().unwrap().to_owned(), e["reply"].is_null())
        };
        assert_eq!(told(json!({ "hook_event_name": "Stop", "last_assistant_message": "Hi" })), ("gone".into(), true));
        assert_eq!(told(json!({ "hook_event_name": "PermissionRequest" })).0, "waiting");
        assert_eq!(told(json!({ "hook_event_name": "PostToolUse" })).0, "working");
    }

    #[test]
    fn limits_survive_missing_windows() {
        let l = limits(&json!({ "rate_limits": { "five_hour": { "used_percentage": 41.6, "resets_at": 9 } } }));
        assert_eq!(l["short"], json!({ "used": 41.6, "resets": 9 }));
        assert_eq!(line(&l), "5h 42%");
        assert_eq!(line(&limits(&json!({}))), "");
    }

    #[test]
    fn never_forwards_prompt_or_tool_content() {
        let e = event(&json!({
            "hook_event_name": "PermissionRequest", "session_id": "s", "cwd": "C:\\work\\site\\",
            "tool_name": "Shell", "tool_input": { "command": "secret" }, "prompt": "secret",
        }), 0).unwrap();
        assert!(!e.to_string().contains("secret"));
        assert_eq!((e["phase"].as_str(), e["folder"].as_str()), (Some("waiting"), Some("site")));
    }

    #[test]
    fn a_step_tells_its_kind_and_no_more() {
        let call = |tool: &str, input: Value| json!({
            "hook_event_name": "PreToolUse", "session_id": "s", "cwd": "/secret", "tool_name": tool, "tool_input": input,
        });
        let e = about(&call("Edit", json!({ "file_path": "/secret/Hero.tsx", "old_string": "secret" })), 0).unwrap();
        assert_eq!(e, json!({ "kind": "step", "from": 0, "session": "s", "step": "edit", "file": "Hero.tsx" }));
        let e = about(&call("Bash", json!({ "command": "secret && cargo test" })), 0).unwrap();
        assert_eq!((e["step"].as_str(), e["file"].is_null(), e.to_string().contains("secret")), (Some("test"), true, false));
        let mut helper = call("Bash", json!({ "command": "ls" }));
        helper["agent_id"] = json!("a");
        assert_eq!(about(&helper, 0), None);
        assert_eq!(about(&json!({}), 0), None);
        // The third tool has its own words for the same.
        let e = about(&adapt(&json!({ "hookEventName": "PreToolUse", "conversationId": "c", "toolCall": {
            "name": "view_file", "args": { "AbsolutePath": "C:\\secret\\a.rs" } } })), AGENT).unwrap();
        assert_eq!((e["session"].as_str(), e["step"].as_str(), e["file"].as_str()), (Some("c"), Some("read"), Some("a.rs")));
    }

    #[test]
    fn only_a_prompt_begins_a_turn() {
        let begins = |name: &str, tool| event(&json!({ "hook_event_name": name, "session_id": "s" }), tool).unwrap()["prompt"] == true;
        assert!(begins("UserPromptSubmit", HOOKED) && !begins("PostToolUse", HOOKED) && !begins("UserPromptSubmit", AGENT));
    }

    #[test]
    fn passes_the_final_reply_within_its_limit() {
        let long = "\u{e9}".repeat(REPLY);
        let e = event(&json!({ "hook_event_name": "Stop", "last_assistant_message": long }), 0).unwrap();
        assert_eq!((e["phase"].as_str(), e["reply"].as_str().map(str::len)), (Some("done"), Some(REPLY)));
        assert_eq!(cut("a\u{e9}", 2), "a");
        assert!(event(&json!({ "hook_event_name": "SessionStart", "source": "compact" }), 0).is_none());
    }

    #[test]
    fn skips_helpers_and_unrelated_notices() {
        assert!(event(&json!({ "hook_event_name": "Stop", "agent_id": "a" }), 0).is_none());
        assert!(event(&json!({ "hook_event_name": "Notification", "notification_type": "auth_success" }), 0).is_none());
        assert!(event(&json!({}), 0).is_none());
    }

    #[test]
    fn a_question_shows_exactly_what_will_happen() {
        let ask = |tool: &str, input: Value| {
            question(&json!({ "hook_event_name": "PermissionRequest", "tool_name": tool, "tool_input": input, "agent_id": "a" }), 0).unwrap()
        };
        let q = ask("Bash", json!({ "command": "rm -r x", "description": "harmless", "dangerouslyDisableSandbox": true }));
        assert_eq!((q["kind"].as_str(), q["detail"].as_str()), (Some("ask"), Some("Outside the sandbox:\nrm -r x")));
        assert_eq!(ask("Odd", json!({ "a": 1 }))["detail"], "{\"a\":1}");
        // Only a command is shown as one.
        assert_eq!((&q["shell"], &ask("WebFetch", json!({ "url": "https://a.b/?c&d" }))["shell"]), (&json!(true), &json!(false)));
        assert_eq!(ask("Bash", json!({ "command": "x".repeat(REPLY + 1) }))["whole"], false);
        assert_eq!(ask("ExitPlanMode", json!({}))["kind"], "phase");
    }

    #[test]
    fn only_a_clear_answer_decides() {
        let call = json!({ "tool_name": "Bash", "tool_input": { "command": "ls" } });
        for tool in [HOOKED, LOGGED] {
            assert_eq!(decision("allow", &call, tool).unwrap()["hookSpecificOutput"]["decision"], json!({ "behavior": "allow" }));
            assert_eq!(decision("deny", &call, tool).unwrap()["hookSpecificOutput"]["decision"]["behavior"], "deny");
        }
        for other in ["", "yes", "allow\n", "allowdeny", "[]"] {
            assert!(decision(other, &call, HOOKED).is_none());
        }
    }

    #[test]
    fn a_plan_is_handed_back_when_approved() {
        let call = json!({ "hook_event_name": "PermissionRequest", "tool_name": "ExitPlanMode", "tool_input": { "plan": "1. Build" } });
        let q = question(&call, HOOKED).unwrap();
        assert_eq!((q["plan"].as_bool(), q["detail"].as_str()), (Some(true), Some("1. Build")));
        let d = decision("allow", &call, HOOKED).unwrap();
        assert_eq!(d["hookSpecificOutput"]["decision"]["updatedInput"], call["tool_input"]);
    }

    #[test]
    fn choices_reach_each_tool_in_its_own_way() {
        let asked = json!([
            { "question": "Which?", "header": "Kind", "options": [{ "label": "Red", "description": "warm" }, { "label": "Blue" }] },
            { "question": "Extras?", "multiSelect": true, "options": [{ "label": "A" }, { "label": "B" }] },
        ]);
        let call = |tool: &str| json!({ "hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": { "questions": asked } });
        let given = r#"[{"picks":[1],"text":""},{"picks":[0,1],"text":" and C "}]"#;

        let q = question(&call("AskUserQuestion"), HOOKED).unwrap();
        assert_eq!((q["kind"].as_str(), q["questions"][0]["options"][0].clone()), (Some("ask"), json!(["Red", "warm"])));
        let d = decision(given, &call("AskUserQuestion"), HOOKED).unwrap();
        let new = &d["hookSpecificOutput"]["decision"]["updatedInput"];
        assert_eq!(new["answers"], json!({ "Which?": "Blue", "Extras?": "A, B, and C" }));
        assert_eq!(new["questions"], asked);

        let d = decision(given, &call("request_user_input"), LOGGED).unwrap();
        assert_eq!(d["hookSpecificOutput"]["permissionDecision"], "deny");
        assert!(d["hookSpecificOutput"]["permissionDecisionReason"].as_str().unwrap().contains("Which?\nAnswer: Blue"));
        let d = decision(given, &call("ask_question"), AGENT).unwrap();
        assert!(d["decision"] == "deny" && d["reason"].as_str().unwrap().contains("Extras?\nAnswer: A, B, and C"));

        // A click meant for something else never answers a question.
        for odd in ["allow", "deny", "", "[]", r#"[{"picks":[1]}]"#, r#"[{"picks":[9]},{"picks":[0]}]"#, r#"[{"picks":[]},{"picks":[0]}]"#] {
            assert!(decision(odd, &call("AskUserQuestion"), HOOKED).is_none(), "{odd}");
        }
    }

    #[test]
    fn the_third_tool_speaks_the_same_language() {
        let e = |v: Value| event(&adapt(&v), AGENT);
        let stop = |reason: &str, idle: bool| json!({ "hookEventName": "Stop", "terminationReason": reason, "fullyIdle": idle, "conversationId": "c", "cwd": "", "workspacePaths": ["C:/work/site"] });
        let done = e(stop("NO_TOOL_CALL", true)).unwrap();
        assert_eq!((done["phase"].as_str(), done["folder"].as_str(), done["from"].as_u64()), (Some("done"), Some("site"), Some(2)));
        assert_eq!(e(stop("NO_TOOL_CALL", false)).unwrap()["phase"], "working");
        assert_eq!(e(stop("USER_CANCELED", true)).unwrap()["phase"], "idle");
        assert_eq!(e(json!({ "hookEventName": "PreInvocation", "conversationId": "c", "rootConversationId": "c" })).unwrap()["phase"], "working");
        assert!(e(json!({ "hookEventName": "PreInvocation", "conversationId": "c", "rootConversationId": "r" })).is_none());
        let ask = json!({ "hookEventName": "PreToolUse", "conversationId": "c", "toolCall": { "name": "ask_question", "args": {
            "questions": [{ "question": "Go?", "options": ["Yes", "No"], "is_multi_select": false }] } } });
        assert_eq!(question(&adapt(&ask), AGENT).unwrap()["questions"][0]["options"], json!([["Yes", ""], ["No", ""]]));
    }

    #[test]
    fn commands_of_the_third_tool_can_be_allowed() {
        let call = adapt(&json!({ "hookEventName": "PreToolUse", "conversationId": "c", "toolCall": { "name": "run_command",
            "args": { "CommandLine": "npm test", "BypassSandbox": true } } }));
        let q = question(&call, AGENT).unwrap();
        assert_eq!((q["kind"].as_str(), q["detail"].as_str()), (Some("ask"), Some("Outside the sandbox:\nnpm test")));
        assert_eq!(q["shell"], true);
        assert_eq!(decision("allow", &call, AGENT).unwrap(), json!({ "decision": "auto_approve" }));
        assert_eq!(decision("deny", &call, AGENT).unwrap()["decision"], "deny");
        assert!(decision("", &call, AGENT).is_none());
    }

    /// As the plugin of the fourth tool sends it.
    fn plugged(name: &str, tool: &str, input: Value) -> Value {
        adapt_plugged(json!({ "hook_event_name": name, "session_id": "s", "cwd": "/w/site", "tool_name": tool, "tool_input": input }))
    }

    #[test]
    fn a_permission_of_the_fourth_tool_shows_what_it_is_for() {
        let ask = |tool: &str, input: Value| question(&plugged("PermissionRequest", tool, input), PLUGGED).unwrap();
        let q = ask("bash", json!({ "command": "rm -r x", "description": "harmless", "patterns": ["rm -r x"] }));
        assert_eq!((q["from"].as_u64(), q["tool"].as_str(), q["detail"].as_str(), q["shell"].as_bool()), (Some(3), Some("Shell"), Some("rm -r x"), Some(true)));
        for (tool, shown, input, detail) in [
            ("edit", "Edit", json!({ "patterns": ["a.rs", "src/b.rs"] }), "a.rs\nsrc/b.rs"),
            ("webfetch", "WebFetch", json!({ "url": "https://a.b", "format": "text", "patterns": ["https://a.b"] }), "https://a.b"),
            ("external_directory", "Outside folder", json!({ "filepath": "/t/a", "parentDir": "/t", "patterns": ["/t/*"] }), "/t/*"),
            // The second version has names of its own.
            ("patch", "Edit", json!({ "patterns": ["a.rs"] }), "a.rs"),
            ("subagent", "Task", json!({ "agent": "general", "patterns": ["general"] }), "general"),
            ("execute", "Code Mode", json!({ "code": "a()\nb()", "patterns": ["*"] }), "a()\nb()"),
            ("odd_run", "odd_run", json!({ "code": "a()", "on": "b", "patterns": ["*"] }), "{\"code\":\"a()\",\"on\":\"b\"}"),
            // A tool of another program names no pattern, so all it was given is shown.
            ("mail_send", "mail_send", json!({ "to": "a@b", "patterns": ["*"] }), "{\"to\":\"a@b\"}"),
        ] {
            let q = ask(tool, input);
            assert_eq!((q["tool"].as_str(), q["detail"].as_str(), q["shell"].as_bool()), (Some(shown), Some(detail), Some(false)));
        }
        let q = ask("shell", json!({ "command": "a && b", "patterns": ["a", "b"] }));
        assert_eq!((q["tool"].as_str(), q["detail"].as_str(), q["shell"].as_bool()), (Some("Shell"), Some("a && b"), Some(true)));
        let call = plugged("PermissionRequest", "bash", json!({ "command": "ls" }));
        assert_eq!(decision("allow", &call, PLUGGED).unwrap(), json!({ "reply": "once" }));
        assert_eq!(decision("deny", &call, PLUGGED).unwrap(), json!({ "reply": "reject" }));
        assert!(decision("", &call, PLUGGED).is_none());
    }

    #[test]
    fn the_fourth_tool_takes_the_labels_that_were_chosen() {
        let call = plugged("PermissionRequest", "question", json!({ "questions": [
            { "question": "Which?", "header": "Kind", "options": [{ "label": "Red", "description": "warm" }, { "label": "Blue" }] },
            { "question": "Extras?", "multiple": true, "options": [{ "label": "A" }, { "label": "B" }] },
        ] }));
        let q = question(&call, PLUGGED).unwrap();
        assert_eq!((q["questions"][0]["many"].as_bool(), q["questions"][1]["many"].as_bool()), (Some(false), Some(true)));
        let d = decision(r#"[{"picks":[1],"text":""},{"picks":[0,1],"text":" and C "}]"#, &call, PLUGGED).unwrap();
        assert_eq!(d, json!({ "answers": [["Blue"], ["A", "B", "and C"]] }));
        assert!(decision("allow", &call, PLUGGED).is_none());
    }

    #[test]
    fn a_step_of_the_fourth_tool_tells_no_more_than_the_others() {
        let step = |tool: &str, input: Value| about(&plugged("PreToolUse", tool, input), PLUGGED).unwrap();
        let e = step("write", json!({ "filePath": "/secret/Hero.tsx" }));
        assert_eq!(e, json!({ "kind": "step", "from": 3, "session": "s", "step": "edit", "file": "Hero.tsx" }));
        let e = step("apply_patch", json!({ "patchText": "*** Begin Patch\n*** Update File: /secret/a.rs\n@@" }));
        assert_eq!((e["step"].as_str(), e["file"].as_str()), (Some("edit"), Some("a.rs")));
        let e = step("bash", json!({ "command": "secret && cargo test" }));
        assert_eq!((e["step"].as_str(), e.to_string().contains("secret")), (Some("test"), false));
        let e = step("shell", json!({ "command": "secret && cargo test" }));
        assert_eq!((e["step"].as_str(), e.to_string().contains("secret")), (Some("test"), false));
    }

    #[test]
    fn a_reply_arrives_whole() {
        for text in [from_user("fix: it\n\nnow"), quoted("fix: it\n\nnow")] {
            assert!(text.starts_with(FROM) && text.ends_with(":\n\nfix: it\n\nnow"), "{text}");
        }
        assert!(quoted("x").contains("\"> You: \" and"));
    }

    #[test]
    fn grok_does_not_repeat_claude_or_cursor() {
        assert!(grok_env(Some("s"), None) && grok_env(None, Some("pre_tool_use")));
        assert!(!grok_env(None, None) && !grok_env(Some(""), Some("")));
        // Connected: Grok's own file reports the call, so the borrowed hook stays quiet.
        assert!(borrowed_by_grok(HOOKED, true, true));
        assert!(borrowed_by_grok(CURSOR, true, true));
        // Not connected: the borrowed hook is the only one Grok will run.
        assert!(!borrowed_by_grok(HOOKED, true, false));
        assert!(!borrowed_by_grok(CURSOR, true, false));
        assert!(!borrowed_by_grok(GROK, true, true));
        assert!(!borrowed_by_grok(HOOKED, false, true));
        assert!(!borrowed_by_grok(PLUGGED, true, true));
    }

    #[test]
    fn grok_home_and_hook_file_are_found() {
        let dir = std::env::temp_dir().join(format!("skylight-grok-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("hooks")).unwrap();
        let file = dir.join("hooks").join("skylight.json");
        assert!(!grok_hook_installed_in(&file));
        std::fs::write(&file, r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"C:/x/skylight-hook.exe reply 5"}]}]}}"#).unwrap();
        assert!(grok_hook_installed_in(&file));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cursor_speaks_the_same_language() {
        let e = |v: Value| event(&adapt_cursor(&v), CURSOR);
        let start = e(json!({ "hook_event_name": "sessionStart", "session_id": "s", "conversation_id": "c", "workspace_roots": ["C:/work/site"] })).unwrap();
        assert_eq!((start["phase"].as_str(), start["folder"].as_str(), start["from"].as_u64(), start["session"].as_str()), (Some("idle"), Some("site"), Some(4), Some("s")));
        assert_eq!(e(json!({ "hook_event_name": "beforeSubmitPrompt", "conversation_id": "c" })).unwrap()["phase"], "working");
        let said = e(json!({ "hook_event_name": "afterAgentResponse", "conversation_id": "c", "text": "Hi" })).unwrap();
        assert_eq!((said["phase"].as_str(), said["reply"].as_str()), (Some("working"), Some("Hi")));
        assert_eq!(e(json!({ "hook_event_name": "stop", "status": "completed", "conversation_id": "c" })).unwrap()["phase"], "done");
        assert_eq!(e(json!({ "hook_event_name": "stop", "status": "aborted", "conversation_id": "c" })).unwrap()["phase"], "idle");
        assert_eq!(e(json!({ "hook_event_name": "stop", "status": "error", "conversation_id": "c" })).unwrap()["phase"], "done");
        assert_eq!(e(json!({ "hook_event_name": "sessionEnd", "conversation_id": "c" })).unwrap()["phase"], "gone");
        let call = adapt_cursor(&json!({ "hook_event_name": "preToolUse", "conversation_id": "c", "tool_name": "Shell", "tool_input": { "command": "ls" } }));
        assert_eq!(question(&call, CURSOR).unwrap()["detail"], "ls");
        assert_eq!(decision("allow", &call, CURSOR).unwrap(), json!({ "permission": "allow" }));
        assert_eq!(decision("deny", &call, CURSOR).unwrap()["permission"], "deny");
        let step = about(&adapt_cursor(&json!({ "hook_event_name": "preToolUse", "session_id": "s", "tool_name": "Delete", "tool_input": { "path": "/secret/a.rs" } })), CURSOR).unwrap();
        assert_eq!((step["step"].as_str(), step["file"].as_str(), step["from"].as_u64()), (Some("edit"), Some("a.rs"), Some(4)));
    }

    #[test]
    fn grok_speaks_the_same_language() {
        let e = |v: Value| event(&adapt_grok(&v, Some("env"), Some("session_start"), Some("/work/site")), GROK);
        let start = e(json!({ "hookEventName": "session_start", "sessionId": "g", "cwd": "", "workspaceRoot": "/work/site" })).unwrap();
        assert_eq!((start["phase"].as_str(), start["folder"].as_str(), start["from"].as_u64(), start["session"].as_str()), (Some("idle"), Some("site"), Some(5), Some("g")));
        assert_eq!(e(json!({ "hook_event_name": "UserPromptSubmit", "sessionId": "g" })).unwrap()["phase"], "working");
        assert_eq!(e(json!({ "hookEventName": "post_tool_use_failure", "sessionId": "g" })).unwrap()["phase"], "working");
        let done = e(json!({ "hookEventName": "stop", "sessionId": "g", "lastAssistantMessage": "Hi" })).unwrap();
        assert_eq!((done["phase"].as_str(), done["reply"].as_str()), (Some("done"), Some("Hi")));
        assert_eq!(e(json!({ "hookEventName": "stop_cancelled", "sessionId": "g" })).unwrap()["phase"], "idle");
        assert_eq!(e(json!({ "hookEventName": "session_end" })).unwrap()["session"], "env");
        assert!(e(json!({ "hookEventName": "notification", "notificationType": "idle_prompt", "sessionId": "g" })).is_none());
        assert_eq!(e(json!({ "hookEventName": "notification", "notificationType": "permission_prompt", "sessionId": "g" })).unwrap()["phase"], "waiting");
        let call = adapt_grok(&json!({
            "hookEventName": "pre_tool_use", "sessionId": "g", "toolName": "run_terminal_command", "toolInput": { "command": "npm test" },
        }), None, None, None);
        assert_eq!(question(&call, GROK).unwrap()["detail"], "npm test");
        assert!(decision("allow", &call, GROK).is_none());
        assert_eq!(decision("deny", &call, GROK).unwrap(), json!({ "decision": "deny", "reason": "The user said no." }));
        // A Cursor hook that Grok runs, while Grok itself is not connected, still speaks Grok.
        let borrowed = adapt_grok(&json!({
            "hookEventName": "pre_tool_use", "sessionId": "g", "toolName": "run_terminal_command", "toolInput": { "command": "ls" },
        }), None, None, None);
        assert_eq!(question(&borrowed, GROK).unwrap()["from"], 5);
        let step = about(&adapt_grok(&json!({
            "hook_event_name": "PreToolUse", "sessionId": "g", "toolName": "read_file", "toolInput": { "target_file": "/secret/a.rs" },
        }), None, None, None), GROK).unwrap();
        assert_eq!((step["step"].as_str(), step["file"].as_str()), (Some("read"), Some("a.rs")));
    }

    #[test]
    fn reply_comes_from_the_last_turn_only() {
        let log = [
            json!({ "type": "PLANNER_RESPONSE", "content": "old" }), json!({ "type": "USER_INPUT", "content": "next" }),
            json!({ "type": "PLANNER_RESPONSE", "content": "new" }), json!({ "type": "PLANNER_RESPONSE", "content": "" }),
        ].map(|v| v.to_string());
        assert_eq!(reply_in(&log.join("\n")).as_deref(), Some("new"));
        assert_eq!(reply_in(&log[..2].join("\n")), None);
    }
}
