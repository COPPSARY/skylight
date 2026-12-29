//! Python for plugins on a PC that has none. Windows only comes with a stand-in
//! that leads to its shop. The small one from python.org is then kept beside the
//! plugins and used by them alone: nothing else on the PC changes.

use crate::config::Config;
use crate::sources::{voice::sha256, web};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::{env, fs, io};

const HOST: &str = "www.python.org";
const FROM: &str = "/ftp/python/3.13.14/python-3.13.14-embed-amd64.zip";
const SIZE: usize = 10_964_839;
const HASH: &str = "90b4e5b9898b72d744650524bff92377c367f44bd5fbd09e3148656c080ad907";
const VERSION: &str = "3.13.14";
/// With this file it would not find the other files of a plugin.
const FENCE: &str = "python313._pth";

fn home() -> PathBuf {
    Config::path().with_file_name("python")
}

/// Whether a plugin that starts with this word wants Python.
pub fn is(program: &str) -> bool {
    let name = program.to_ascii_lowercase();
    matches!(name.strip_suffix(".exe").unwrap_or(&name), "python" | "python3" | "py")
}

/// The one kept here, for a PC without its own.
pub fn own(program: &str) -> Option<PathBuf> {
    if !is(program) || on_the_pc(program, &env::var_os("PATH")?) {
        return None;
    }
    Some(home().join(VERSION).join("python.exe")).filter(|p| p.is_file())
}

/// What Windows would start, unless it is the stand-in or came from the shop. Those are only told apart by starting them.
fn on_the_pc(program: &str, path: &std::ffi::OsStr) -> bool {
    let file = Path::new(program).with_extension("exe");
    env::split_paths(path).any(|p| {
        let shop = p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"));
        !shop && p.is_absolute() && p.join(&file).is_file()
    })
}

/// Gets it, if it is not there yet.
pub fn bring() -> io::Result<()> {
    // Several plugins may want it at once.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let there = home().join(VERSION);
    if there.join("python.exe").is_file() {
        return Ok(());
    }
    let mut all = Vec::with_capacity(SIZE);
    web::fetch(HOST, FROM, SIZE, &mut |part| {
        all.extend_from_slice(part);
        Ok(())
    })?;
    unpack(&all, HASH, &there)
}

fn unpack(zip: &[u8], hash: &str, there: &Path) -> io::Result<()> {
    if sha256(zip).iter().map(|b| format!("{b:02x}")).collect::<String>() != hash {
        return Err(io::Error::other("not the file that was looked at"));
    }
    let new = there.with_extension("new");
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new)?;
    let done = fill(zip, &new).and_then(|()| {
        // Half of one, from before.
        let _ = fs::remove_dir_all(there);
        fs::rename(&new, there)
    });
    if done.is_err() {
        let _ = fs::remove_dir_all(&new);
    }
    done
}

fn fill(zip: &[u8], new: &Path) -> io::Result<()> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let file = new.join("python.zip");
    fs::write(&file, zip)?;
    // Comes with Windows, and is not looked for elsewhere.
    let tar = PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32\\tar.exe");
    let done = Command::new(tar).arg("-xf").arg(&file).arg("-C").arg(new).creation_flags(CREATE_NO_WINDOW).status()?;
    if !done.success() || !new.join("python.exe").is_file() {
        return Err(io::Error::other("could not be unpacked"));
    }
    fs::remove_file(new.join(FENCE)).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })?;
    fs::remove_file(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_python_counts() {
        assert!(is("python") && is("Python3.exe") && is("py"));
        assert!(!is("node") && !is("./python") && !is("pythonista"));
        let dir = env::temp_dir().join(format!("skylight-python-{}", std::process::id()));
        let (real, shop) = (dir.join("Python313"), dir.join("WindowsApps"));
        for one in [&real, &shop] {
            fs::create_dir_all(one).unwrap();
            fs::write(one.join("python.exe"), "").unwrap();
        }
        assert!(on_the_pc("python", real.as_os_str()));
        assert!(!on_the_pc("python3", real.as_os_str()));
        assert!(!on_the_pc("python", shop.as_os_str()));
        assert!(on_the_pc("python", &env::join_paths([&shop, &real]).unwrap()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn another_file_is_never_unpacked() {
        let there = env::temp_dir().join(format!("skylight-python-bad-{}", std::process::id()));
        assert!(unpack(b"something else", HASH, &there).is_err());
        assert!(!there.exists() && !there.with_extension("new").exists());
    }

    /// Downloads 11 MB, so only when asked: cargo test -- --ignored python
    #[test]
    #[ignore]
    fn it_runs_a_plugin_with_files_beside_it() {
        let dir = env::temp_dir().join(format!("skylight-python-real-{}", std::process::id()));
        let mut all = vec![];
        web::fetch(HOST, FROM, SIZE, &mut |part| { all.extend_from_slice(part); Ok(()) }).unwrap();
        unpack(&all, HASH, &dir.join(VERSION)).unwrap();
        fs::write(dir.join("helper.py"), "word = 'found'").unwrap();
        fs::write(dir.join("main.py"), "import ctypes, json, ssl, winreg, helper; print(helper.word)").unwrap();
        let said = Command::new(dir.join(VERSION).join("python.exe")).arg("main.py").current_dir(&dir).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), "found");
        let _ = fs::remove_dir_all(dir);
    }
}
