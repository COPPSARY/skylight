//! What a right click on Start offers. Windows keeps its entries as links in
//! folders, so what is changed there shows up here.

use super::{Act, Row};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Power {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// The entries that Windows brings: part of the name of the link, what it is
/// called, its sign, and the letter that picks it.
const KNOWN: &[(&str, &str, char, char)] = &[
    ("AppsAndFeatures", "Installed apps", '\u{e71d}', 'P'), ("Mobility Center", "Mobility Center", '\u{e7f8}', 'B'),
    ("PowerAndSleep", "Power options", '\u{e945}', 'O'), ("Event Viewer", "Event Viewer", '\u{e9f9}', 'V'),
    ("SystemAbout", "System", '\u{e977}', 'Y'), ("Device Manager", "Device Manager", '\u{e772}', 'M'),
    ("NetworkStatus", "Network connections", '\u{e968}', 'W'), ("Disk Management", "Disk Management", '\u{eda2}', 'K'),
    ("Computer Management", "Computer Management", '\u{e90f}', 'G'), ("Task Manager", "Task Manager", '\u{e9d9}', 'T'),
    ("Control Panel", "Settings", '\u{e713}', 'N'), ("Windows Explorer", "File Explorer", '\u{ec50}', 'E'),
    ("Search", "Search", '\u{e721}', 'S'), ("Run", "Run", '\u{e768}', 'R'), ("Desktop", "Desktop", '\u{e7f4}', 'D'),
];

fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Microsoft\\Windows\\WinX")
}

/// Names of what is in a folder, last first, as Windows shows them.
fn inside(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(folder).into_iter().flatten().flatten()
        .filter_map(|f| f.file_name().into_string().ok()).filter(|n| !n.eq_ignore_ascii_case("desktop.ini")).collect();
    all.sort_by(|a, b| b.cmp(a));
    all
}

/// One entry for the link `file`. `terminal` is there on newer versions of Windows,
/// which use it in place of the older one.
fn entry(folder: &Path, file: &str, terminal: bool) -> Option<Row> {
    let name = file.strip_suffix(".lnk")?;
    let name = name.split_once(" - ").map_or(name, |n| n.1);
    let path = folder.join(file).to_string_lossy().into_owned();
    let row = |text: &str, sign, act, letter| Some(Row { text: text.into(), sign, act, apart: false, letter, on: false, pic: None });
    if name.contains("PowerShell") || name.contains("Command Prompt") {
        // The first of the two is the one with all rights.
        let all = file.starts_with("01");
        let what = if terminal { "Terminal" } else { name };
        let run = if terminal { "wt.exe" } else if name.contains("PowerShell") { "powershell.exe" } else { "cmd.exe" };
        return if all {
            row(&format!("{what} (Admin)"), '\u{ea18}', Act::Admin(run.into()), Some('A'))
        } else {
            row(what, '\u{e756}', Act::Open(run.into()), Some('I'))
        };
    }
    let known = KNOWN.iter().find(|k| name.eq_ignore_ascii_case(k.0));
    let act = match known.map(|k| k.0) {
        Some("Search") => Act::Find,
        Some("Run") => Act::Run,
        Some("Desktop") => Act::Desktop,
        _ => Act::Open(path),
    };
    known.map_or_else(|| row(name, '\u{e8a7}', act.clone(), None), |k| row(k.1, k.2, act.clone(), Some(k.3)))
}

pub fn start() -> Vec<Row> {
    let terminal = std::env::var_os("LOCALAPPDATA").is_some_and(|l| Path::new(&l).join("Microsoft\\WindowsApps\\wt.exe").symlink_metadata().is_ok());
    read(&folder(), terminal)
}

fn read(from: &Path, terminal: bool) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    let more = Row { text: "Shut down or sign out".into(), sign: '\u{e7e8}', act: Act::More, apart: true, letter: Some('U'), on: false, pic: None };
    let groups = inside(from);
    for (i, group) in groups.iter().enumerate() {
        let last = i + 1 == groups.len();
        if last {
            rows.push(more.clone());
        }
        let at = from.join(group);
        for (n, file) in inside(&at).iter().enumerate() {
            if let Some(mut row) = entry(&at, file, terminal) {
                row.apart = n == 0 && i > 0 && !last;
                rows.push(row);
            }
        }
    }
    if rows.is_empty() {
        rows.push(Row { apart: false, ..more });
    }
    rows
}

/// What "Shut down or sign out" opens.
pub fn leave() -> Vec<Row> {
    let row = |text: &str, sign, what, letter| Row { text: text.into(), sign, act: Act::Power(what), apart: false, letter: Some(letter), on: false, pic: None };
    let mut all = vec![
        row("Lock", '\u{e72e}', Power::Lock, 'L'), row("Sleep", '\u{e708}', Power::Sleep, 'S'), row("Sign out", '\u{f3b1}', Power::SignOut, 'I'),
        row("Restart", '\u{e777}', Power::Restart, 'R'), row("Shut down", '\u{e7e8}', Power::ShutDown, 'U'),
    ];
    all[3].apart = true;
    all
}

impl Power {
    pub fn go(self) {
        use std::os::windows::process::CommandExt;
        let shut = |how: &str| {
            let _ = std::process::Command::new("shutdown.exe").args([how].into_iter().chain((how != "/l").then_some(["/t", "0"]).into_iter().flatten()))
                .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0).spawn();
        };
        match self {
            Power::Lock => drop(unsafe { windows::Win32::System::Shutdown::LockWorkStation() }),
            // It only comes back once the computer is awake again.
            Power::Sleep => drop(std::thread::spawn(|| unsafe { windows::Win32::System::Power::SetSuspendState(0, 0, 0) })),
            Power::SignOut => shut("/l"),
            Power::Restart => shut("/r"),
            Power::ShutDown => shut("/s"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_come_as_windows_shows_them() {
        let base = std::env::temp_dir().join(format!("dock-winx-{}", std::process::id()));
        for f in ["Group1\\1 - Desktop.lnk", "Group2\\1 - Run.lnk", "Group2\\5 - Task Manager.lnk", "Group3\\01a - Windows PowerShell.lnk",
            "Group3\\02a - Windows PowerShell.lnk", "Group3\\10 - AppsAndFeatures.lnk", "Group3\\desktop.ini", "Group3\\11 - My tool.lnk"] {
            std::fs::create_dir_all(base.join(f).parent().unwrap()).unwrap();
            std::fs::write(base.join(f), "").unwrap();
        }
        let rows = read(&base, true);
        std::fs::remove_dir_all(&base).unwrap();
        let names: Vec<String> = rows.iter().map(|r| format!("{}{}", if r.apart { "| " } else { "" }, r.text)).collect();
        assert_eq!(names, ["My tool", "Installed apps", "Terminal", "Terminal (Admin)", "| Task Manager", "Run", "| Shut down or sign out", "Desktop"]);
        assert_eq!(rows[3].act, Act::Admin("wt.exe".into()));
    }

    #[test]
    fn letters_pick_only_one() {
        for rows in [start(), leave()] {
            let mut all: Vec<char> = rows.iter().filter_map(|r| r.letter).collect();
            let n = all.len();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), n);
        }
    }
}
