//! `sky cargo test` runs a command as usual and shows it on the island.

use skylight_hook::{ancestors, send};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::Path;
use std::process::{exit, Command};
use std::time::Instant;

#[cfg_attr(windows, path = "../windows/run.rs")]
// A Mac starts and finds programs the same way.
#[cfg_attr(unix, path = "../linux/run.rs")]
mod os;
use os::find;

pub fn main() {
    let mut args = std::env::args_os().skip(1);
    let Some(program) = args.next() else {
        eprintln!("Usage: sky <command> [arguments]\nRuns the command and shows its progress on the island.");
        exit(2);
    };
    let args: Vec<OsString> = args.collect();
    let name = title(&program.to_string_lossy(), args.first().map(|a| a.to_string_lossy()).as_deref());
    let folder = std::env::current_dir().ok().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned()));
    let pids = ancestors();
    let tell = |code: Option<i32>, start: Instant| {
        let run: Value = json!({
            "kind": "run", "id": std::process::id(), "name": name, "folder": folder,
            "code": code, "done": code.is_some(), "seconds": start.elapsed().as_secs(), "pids": pids,
        });
        send(&run.to_string());
    };
    let Some(path) = find(&program) else {
        eprintln!("sky: '{}' was not found", program.to_string_lossy());
        tell(Some(127), Instant::now());
        exit(127);
    };
    // Ctrl+C is for the command. This program stays to report the end.
    os::stay();
    let start = Instant::now();
    let mut child = match Command::new(&path).args(&args).spawn() {
        Ok(child) => child,
        Err(e) => {
            eprintln!("sky: could not start '{}': {e}", program.to_string_lossy());
            tell(Some(126), start);
            exit(126);
        }
    };
    tell(None, start);
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
    tell(Some(code), start);
    exit(code);
}

/// Program name plus a plain second word. Anything else could be a secret.
fn title(program: &str, second: Option<&str>) -> String {
    let stem = Path::new(program).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let plain = |w: &&str| w.len() <= 16 && w.starts_with(|c: char| c.is_ascii_alphabetic())
        && w.chars().all(|c| c.is_ascii_alphabetic() || "-:_".contains(c));
    match second.filter(plain) {
        Some(word) => format!("{stem} {word}"),
        None => stem,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_leave_out_anything_that_could_be_secret() {
        assert_eq!(title("cargo", Some("test")), "cargo test");
        let script = if cfg!(windows) { "C:\\bin\\npm.cmd" } else { "/usr/bin/npm" };
        assert_eq!(title(script, Some("build:prod")), "npm build:prod");
        for secret in ["--token=abc", "k3y", "https://a.b/c", "averyveryverylongword", ""] {
            assert_eq!(title("tool", Some(secret)), "tool", "{secret}");
        }
        assert_eq!(title("make", None), "make");
    }

    #[cfg(windows)]
    #[test]
    fn finds_programs_on_the_path() {
        assert!(find(&"cmd".into()).is_some_and(|p| p.is_file()));
        assert!(find(&"cmd.exe".into()).is_some());
        assert!(find(&"no-such-program".into()).is_none());
    }

    #[cfg(not(windows))]
    #[test]
    fn finds_programs_on_the_path() {
        assert!(find(&"sh".into()).is_some_and(|p| p.is_file()));
        assert!(find(&"/bin/sh".into()).is_some());
        assert!(find(&"no-such-program".into()).is_none());
    }
}
