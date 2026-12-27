#![cfg(windows)]
//! A package from the store has one program for both commands.

use std::process::{Command, Stdio};

/// Runs the hook under another name, without anything the island would show.
fn run_as(name: &str) -> (Option<i32>, String) {
    let dir = std::env::temp_dir().join(format!("skylight-names-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join(name);
    std::fs::copy(env!("CARGO_BIN_EXE_skylight-hook"), &exe).unwrap();
    let out = Command::new(&exe).stdin(Stdio::null()).output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    (out.status.code(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn it_is_what_it_is_called() {
    let (code, said) = run_as("SKY.exe");
    assert_eq!(code, Some(2));
    assert!(said.starts_with("Usage: sky "), "{said}");
    assert_eq!(run_as("skylight-hook.exe"), (Some(0), String::new()));
}
