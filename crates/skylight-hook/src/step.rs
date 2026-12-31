//! What an AI tool is doing, as one of a few kinds. Of the command, the search
//! or the address nothing is kept, and of a path only the name of the file.

use serde_json::Value;

/// Kinds of steps, as they are passed on.
pub const EDIT: &str = "edit";
pub const READ: &str = "read";
pub const TEST: &str = "test";
pub const COMMAND: &str = "command";
pub const SEARCH: &str = "search";
pub const WEB: &str = "web";
pub const PAGE: &str = "page";
pub const HELPER: &str = "helper";

/// Longest name passed on, in characters. No system allows a longer one.
const NAME: usize = 255;

/// The kind of a tool call, and the file it is about. None for calls that would
/// tell the user nothing.
pub fn step(tool: &str, input: &Value) -> Option<(&'static str, Option<String>)> {
    let file = || ["file_path", "notebook_path", "TargetFile", "AbsolutePath", "path", "filePath", "target_file", "targetFile"]
        .iter()
        .find_map(|k| name(input[*k].as_str()?));
    Some(match tool {
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" | "Delete" => (EDIT, file()),
        "write_to_file" | "replace_file_content" | "multi_replace_file_content" => (EDIT, file()),
        "Read" | "view_file" => (READ, file()),
        "Bash" | "PowerShell" | "Shell" | "run_command" => {
            let line = ["command", "CommandLine"].iter().find_map(|k| input[*k].as_str());
            (command(line.unwrap_or("")), None)
        }
        "Grep" | "Glob" | "grep_search" | "find_by_name" | "list_dir" => (SEARCH, None),
        "WebSearch" | "search_web" => (WEB, None),
        "WebFetch" | "read_url_content" => (PAGE, None),
        "Task" | "Agent" => (HELPER, None),
        _ => return None,
    })
}

/// The names of the fourth tool in the words of the first. Others stay. Its
/// second version has new names for some.
pub fn plugged(tool: &str) -> &str {
    match tool {
        "bash" | "shell" => "Shell",
        "edit" | "apply_patch" | "patch" => "Edit",
        "write" => "Write",
        "read" => "Read",
        "glob" | "list" => "Glob",
        "grep" => "Grep",
        "webfetch" => "WebFetch",
        "websearch" => "WebSearch",
        "task" | "subagent" => "Task",
        "execute" => "Code Mode",
        "question" => "AskUserQuestion",
        // These two are asked about, but are no tools.
        "external_directory" => "Outside folder",
        "doom_loop" => "Repeated call",
        other => other,
    }
}

/// The names of Grok in the words of the first tool. Others stay.
pub fn grok(tool: &str) -> &str {
    match tool {
        "run_terminal_command" | "Bash" => "Shell",
        "read_file" | "Read" => "Read",
        "search_replace" | "Edit" | "Write" | "MultiEdit" => "Edit",
        "grep" | "Grep" => "Grep",
        "list_dir" | "Glob" | "ListDir" => "Glob",
        "web_search" | "WebSearch" => "WebSearch",
        "spawn_subagent" | "Task" => "Task",
        other => other,
    }
}

/// The last part of a path, whichever system it is from.
pub fn name(path: &str) -> Option<String> {
    let last = path.trim().trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next()?;
    (!last.is_empty()).then(|| last.chars().take(NAME).collect())
}

/// Tells tests from every other command.
pub fn command(line: &str) -> &'static str {
    if commands(line).into_iter().any(tests) { TEST } else { COMMAND }
}

/// The commands of a line. What is in quotes is never taken for one.
fn commands(line: &str) -> Vec<&str> {
    let (mut all, mut from, mut quote) = (vec![], 0, None);
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if matches!(c, ';' | '&' | '|' | '\n' | '(' | ')') => {
                all.push(&line[from..i]);
                from = i + c.len_utf8();
            }
            None => {}
        }
    }
    all.push(&line[from..]);
    all
}

/// Programs that only start another one.
const STARTERS: [&str; 18] = [
    "sudo", "env", "time", "timeout", "cross-env", "npx", "bunx", "pnpx", "sky", "uv", "poetry", "pipenv", "bundle",
    "exec", "run", "python", "python3", "py",
];
/// Programs that run tests and nothing else.
const RUNNERS: [&str; 12] = [
    "pytest", "jest", "vitest", "mocha", "ctest", "rspec", "phpunit", "tox", "nox", "unittest", "gotestsum", "nextest",
];
/// Programs that run tests when told to.
const BUILDERS: [&str; 25] = [
    "cargo", "npm", "pnpm", "yarn", "bun", "deno", "go", "dotnet", "make", "just", "mvn", "mvnw", "gradle", "gradlew",
    "mix", "swift", "rake", "rails", "flutter", "dart", "bazel", "playwright", "composer", "sbt", "zig",
];

fn tests(command: &str) -> bool {
    let word = |w: &str| {
        let last = w.trim_matches(['"', '\'']).rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
        ["exe", "cmd", "bat"].iter().find_map(|e| last.strip_suffix(e)?.strip_suffix('.').map(Into::into)).unwrap_or(last)
    };
    // Switches, `+nightly`, `CI=1` and the seconds of a timeout say nothing.
    let plain = |w: &&str| !w.starts_with(['-', '+']) && !w.contains('=') && !w.starts_with(|c: char| c.is_ascii_digit());
    let mut words = command.split_whitespace().filter(plain).map(word).skip_while(|w| STARTERS.contains(&w.as_str()));
    let Some(program) = words.next() else { return false };
    if RUNNERS.contains(&program.as_str()) {
        return true;
    }
    // Such as `npm run test:unit` or `gradlew :app:test`.
    let named = |w: String| w.split([':', '-']).any(|p| matches!(p, "test" | "tests" | "nextest"));
    // These run a program of the user, the others one of their own tasks.
    let runs = matches!(program.as_str(), "cargo" | "go" | "dotnet");
    let what = words.find(|w| w != "clean" && (runs || w != "run"));
    BUILDERS.contains(&program.as_str()) && what.is_some_and(named)
}

#[cfg(test)]
mod test {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_kind_and_the_name_of_a_file_are_left() {
        let is = |tool: &str, input: Value| step(tool, &input);
        assert_eq!(is("Edit", json!({ "file_path": "/home/me/secret/Hero.tsx", "new_string": "x" })), Some((EDIT, Some("Hero.tsx".into()))));
        assert_eq!(is("Write", json!({ "file_path": "C:\\secret\\a b.rs" })), Some((EDIT, Some("a b.rs".into()))));
        assert_eq!(is("view_file", json!({ "AbsolutePath": "/secret/main.go" })), Some((READ, Some("main.go".into()))));
        assert_eq!(is("Bash", json!({ "command": "curl secret" })), Some((COMMAND, None)));
        assert_eq!(is("WebSearch", json!({ "query": "secret" })), Some((WEB, None)));
        assert_eq!(is("WebFetch", json!({ "url": "https://secret" })), Some((PAGE, None)));
        // Without a path it is still an edit, and what is not known says nothing.
        assert_eq!(is("Edit", json!({})), Some((EDIT, None)));
        assert_eq!(is("Delete", json!({ "path": "/secret/gone.rs" })), Some((EDIT, Some("gone.rs".into()))));
        assert_eq!(is("Read", json!({ "target_file": "/secret/main.go" })), Some((READ, Some("main.go".into()))));
        assert_eq!(is("mcp__mail__send", json!({ "to": "secret" })), None);
        assert_eq!(grok("run_terminal_command"), "Shell");
        assert_eq!(is(grok("search_replace"), json!({ "filePath": "/secret/a.rs" })), Some((EDIT, Some("a.rs".into()))));
    }

    #[test]
    fn names_come_from_any_path() {
        for (path, want) in [("a/b/", Some("b")), ("b", Some("b")), ("C:\\x\\y.rs", Some("y.rs")), ("/", None), ("  ", None), ("", None)] {
            assert_eq!(name(path).as_deref(), want, "{path}");
        }
        assert_eq!(name(&"\u{e9}".repeat(400)).unwrap().chars().count(), NAME);
    }

    #[test]
    fn tests_are_told_from_other_commands() {
        for line in [
            "cargo test", "cargo +nightly test -p x", "cd web && npm test", "npm run test:unit", "pnpm test", "npx vitest run",
            "CI=1 yarn test", "python -m pytest -q", "./gradlew :app:test", "gradlew.bat clean test", "go test ./...",
            "timeout 60 cargo nextest run", "/usr/bin/pytest", "(cd a; make test)", "sky cargo test", "\"C:/x/pytest.exe\" a",
        ] {
            assert_eq!(command(line), TEST, "{line}");
        }
        for line in [
            "", "cargo build", "ls test", "git commit -m \"Fix; cargo test\"", "echo 'a && npm test'", "npm install jest", "cat pytest.ini",
            "cargo run test-data", "rm -rf tests", "'", "&&",
        ] {
            assert_eq!(command(line), COMMAND, "{line}");
        }
    }
}
