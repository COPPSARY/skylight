//! The chat app's local socket, and keeping its sign-in.

use super::frames;
use crate::sources::media::{decode, Art};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use windows::core::{Error, Result};

/// Wakes the worker from another thread.
#[derive(Clone)]
pub(super) struct Wake(Arc<(UnixStream, UnixStream)>);

impl Wake {
    pub(super) fn new() -> Result<Self> {
        let (from, to) = UnixStream::pair()?;
        from.set_nonblocking(true)?;
        to.set_nonblocking(true)?;
        Ok(Self(Arc::new((from, to))))
    }
    pub(super) fn set(&self) {
        // A full socket means it is set already.
        let _ = (&self.0 .1).write(&[1]);
    }
    fn clear(&self) {
        let mut bytes = [0u8; 64];
        while (&self.0 .0).read(&mut bytes).is_ok_and(|n| n > 0) {}
    }
    /// Sleeps until set, or for `time`.
    pub(super) fn wait(&self, time: Option<Duration>) {
        ready(&[self.0 .0.as_raw_fd()], time);
        self.clear();
    }
}

/// Sleeps until one of these can be read. Says which can.
fn ready(of: &[i32], time: Option<Duration>) -> Vec<bool> {
    let mut all: Vec<_> = of.iter().map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    let time = time.map_or(-1, |t| t.as_millis() as i32);
    unsafe { libc::poll(all.as_mut_ptr(), all.len() as libc::nfds_t, time) };
    all.iter().map(|p| p.revents != 0).collect()
}

pub(super) fn thread_setup() {}

pub(super) fn random(bytes: &mut [u8]) {
    let filled = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(bytes));
    // A secret that is not secret is worse than stopping here.
    filled.expect("no random numbers");
}

pub(crate) fn sha256(data: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(data).into()
}

pub(super) fn picture(bytes: &[u8], side: u32) -> Result<Art> {
    decode(bytes, side)
}

/// Writes a file that only this user can read. It is not encrypted: there is
/// no key here that another program of the same user could not also get.
pub(super) fn keep(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(data)
}

pub(super) fn kept(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// Where the chat app may listen, depending on how it was installed.
fn sockets() -> Vec<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let mut all = vec![];
    for folder in ["", "app/com.discordapp.Discord", "snap.discord", ".flatpak/dev.vencord.Vesktop/xdg-run"] {
        all.extend((0..10).map(|i| base.join(folder).join(format!("discord-ipc-{i}"))));
    }
    all
}

/// The chat app's local socket. Reads wait together with wishes from the
/// island, so nothing here has to look again and again.
pub(super) struct Pipe {
    socket: UnixStream,
    got: Vec<u8>,
}

impl Pipe {
    pub(super) fn open() -> Result<Self> {
        for path in sockets() {
            if let Ok(socket) = UnixStream::connect(path) {
                socket.set_write_timeout(Some(Duration::from_secs(2)))?;
                return Ok(Self { socket, got: vec![] });
            }
        }
        Err(Error::new("the chat app is not running"))
    }

    /// Process that owns the other end.
    pub(super) fn owner(&self) -> Option<u32> {
        let mut who: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = size_of::<libc::ucred>() as libc::socklen_t;
        let got = unsafe {
            libc::getsockopt(self.socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut who).cast(), &mut len)
        };
        (got == 0 && who.pid > 0).then_some(who.pid as u32)
    }

    pub(super) fn send(&mut self, op: u32, m: &Value) -> Result<()> {
        let text = m.to_string();
        let mut raw = op.to_le_bytes().to_vec();
        raw.extend((text.len() as u32).to_le_bytes());
        raw.extend(text.as_bytes());
        Ok(self.socket.write_all(&raw)?)
    }

    /// Sleeps until messages arrive or `wake` is set.
    pub(super) fn wait(&mut self, wake: &Wake) -> Result<Vec<(u32, Value)>> {
        let which = ready(&[self.socket.as_raw_fd(), wake.0 .0.as_raw_fd()], None);
        wake.clear();
        if !which[0] {
            return Ok(vec![]);
        }
        let mut part = [0u8; 16384];
        let n = self.socket.read(&mut part)?;
        if n == 0 {
            return Err(Error::new("closed"));
        }
        self.got.extend_from_slice(&part[..n]);
        frames(&mut self.got).ok_or_else(|| Error::new("not a message"))
    }
}
