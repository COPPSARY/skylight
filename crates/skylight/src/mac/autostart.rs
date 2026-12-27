//! "Open at login" through a launch agent of the user.

use std::path::{Path, PathBuf};

const LABEL: &str = "com.coppsary.skylight";

fn file() -> PathBuf {
    let home = std::env::var_os("HOME").unwrap_or_default();
    PathBuf::from(home).join("Library/LaunchAgents").join(format!("{LABEL}.plist"))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn plist(program: &str) -> String {
    let program = escape(program);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#
    )
}

pub fn enabled() -> bool {
    file().exists()
}

/// Only called when the user clicks the switch. Takes effect at the next login.
pub fn set(on: bool) {
    if !on {
        let _ = std::fs::remove_file(file());
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        point_to(&exe);
    }
}

/// Makes `program` the one that opens at login.
pub fn point_to(program: &Path) {
    let file = file();
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(file, plist(&program.to_string_lossy()));
}

#[cfg(test)]
mod tests {
    #[test]
    fn paths_are_written_safely() {
        assert!(super::plist("/A&B/<c>").contains("<string>/A&amp;B/&lt;c&gt;</string>"));
    }
}
