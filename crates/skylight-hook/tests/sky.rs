#![cfg(unix)]

use serde_json::{json, Value};
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Temp {
    fn new(case: &str) -> Self {
        // Keep the socket path short enough for a Mac.
        let dir = PathBuf::from(format!("/tmp/sky-{}-{case}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str], code: i32, stderr: &str) -> Vec<Value> {
        #[cfg(target_os = "macos")]
        let socket = self.0.join("Library/Application Support/Skylight/skylight.sock");
        #[cfg(target_os = "linux")]
        let socket = self.0.join("skylight.sock");
        fs::create_dir_all(socket.parent().unwrap()).unwrap();
        let listener = UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();

        let mut child = Command::new(env!("CARGO_BIN_EXE_sky")).args(args)
            .current_dir(&self.0).env("HOME", &self.0).env("XDG_RUNTIME_DIR", &self.0)
            .stderr(Stdio::piped()).spawn().unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(5) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("sky timed out");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(code));
        assert_eq!(String::from_utf8(output.stderr).unwrap(), stderr);

        // Once sky exits, all its messages are in the queue.
        let mut runs = Vec::new();
        loop {
            let (line, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == ErrorKind::WouldBlock => return runs,
                Err(e) => panic!("{e}"),
            };
            line.set_nonblocking(true).unwrap();
            let run: Value = serde_json::from_reader(line).unwrap();
            runs.push(json!([run["kind"], run["name"], run.get("code").unwrap(), run["done"]]));
        }
    }
}

#[test]
fn missing_command_reports_only_the_end() {
    let dir = Temp::new("missing");
    let runs = dir.run(&["./missing", "test"], 127, "sky: './missing' was not found\n");
    assert_eq!(runs, [json!(["run", "missing test", 127, true])]);
}

#[test]
fn missing_interpreter_reports_only_the_end() {
    let dir = Temp::new("broken");
    let script = dir.0.join("broken");
    fs::write(&script, format!("#!{}/no-interpreter\n", dir.0.display())).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let error = io::Error::from_raw_os_error(2);
    let runs = dir.run(&["./broken", "--token=abc"], 126, &format!("sky: could not start './broken': {error}\n"));
    assert_eq!(runs, [json!(["run", "broken", 126, true])]);
}

#[test]
fn failing_command_reports_start_then_end() {
    let dir = Temp::new("exit");
    let runs = dir.run(&["/bin/sh", "-c", "exit 7"], 7, "");
    assert_eq!(runs, [json!(["run", "sh", null, false]), json!(["run", "sh", 7, true])]);
}
