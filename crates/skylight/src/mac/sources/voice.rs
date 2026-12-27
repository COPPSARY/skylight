//! The Mac side of the voice chat: the chat app's local socket, the signal
//! that wakes the worker, and the sign-in in the user's keychain.

use super::frames;
use crate::sources::media::{decode, Art};
use serde_json::Value;
use std::ffi::c_void;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use windows::core::{Error, Result};

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    seen: i16,
}

unsafe extern "C" {
    fn poll(all: *mut PollFd, count: u32, wait: i32) -> i32;
}

/// Sleeps until one of these can be read, or for `time`. Says which can.
fn ready(of: &[i32], time: Option<Duration>) -> Vec<bool> {
    const IN: i16 = 1;
    let mut all: Vec<PollFd> = of.iter().map(|fd| PollFd { fd: *fd, events: IN, seen: 0 }).collect();
    let time = time.map_or(-1, |t| t.as_millis() as i32);
    unsafe { poll(all.as_mut_ptr(), all.len() as u32, time) };
    all.iter().map(|f| f.seen != 0).collect()
}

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

/// The chat app's local socket. Reads wait together with wishes from the
/// island, so nothing here has to look again and again.
pub(super) struct Pipe {
    socket: UnixStream,
    got: Vec<u8>,
}

impl Pipe {
    pub(super) fn open() -> Result<Self> {
        // The user's own temporary folder, which others cannot write to.
        let folder = std::env::temp_dir();
        for i in 0..10 {
            if let Ok(socket) = UnixStream::connect(folder.join(format!("discord-ipc-{i}"))) {
                socket.set_write_timeout(Some(Duration::from_secs(2)))?;
                return Ok(Self { socket, got: vec![] });
            }
        }
        Err(Error::new("the chat app is not running"))
    }

    /// Process that owns the other end.
    pub(super) fn owner(&self) -> Option<u32> {
        unsafe extern "C" {
            fn getsockopt(socket: i32, level: i32, name: i32, value: *mut u32, size: *mut u32) -> i32;
        }
        const SOL_LOCAL: i32 = 0;
        const LOCAL_PEERPID: i32 = 2;
        let (mut pid, mut size) = (0u32, 4u32);
        let done = unsafe { getsockopt(self.socket.as_raw_fd(), SOL_LOCAL, LOCAL_PEERPID, &mut pid, &mut size) };
        (done == 0 && pid > 0).then_some(pid)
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
        frames(&mut self.got).ok_or_else(|| Error::new("not the chat app"))
    }
}

pub(super) fn thread_setup() {}

pub(super) fn random(bytes: &mut [u8]) {
    unsafe extern "C" {
        fn arc4random_buf(buffer: *mut u8, size: usize);
    }
    unsafe { arc4random_buf(bytes.as_mut_ptr(), bytes.len()) };
}

pub(crate) fn sha256(data: &[u8]) -> [u8; 32] {
    unsafe extern "C" {
        fn CC_SHA256(data: *const u8, length: u32, out: *mut u8) -> *mut u8;
    }
    let mut hash = [0u8; 32];
    unsafe { CC_SHA256(data.as_ptr(), data.len() as u32, hash.as_mut_ptr()) };
    hash
}

pub(super) fn picture(bytes: &[u8], side: u32) -> Result<Art> {
    decode(bytes, side).ok_or_else(|| Error::new("not a picture"))
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecKeychainAddGenericPassword(
        keychain: *const c_void, service_length: u32, service: *const u8, account_length: u32, account: *const u8,
        length: u32, data: *const c_void, item: *mut *const c_void,
    ) -> i32;
    fn SecKeychainFindGenericPassword(
        keychain: *const c_void, service_length: u32, service: *const u8, account_length: u32, account: *const u8,
        length: *mut u32, data: *mut *mut c_void, item: *mut *const c_void,
    ) -> i32;
    fn SecKeychainItemModifyAttributesAndData(item: *const c_void, list: *const c_void, length: u32, data: *const c_void) -> i32;
    fn SecKeychainItemFreeContent(list: *const c_void, data: *mut c_void) -> i32;
    fn SecKeychainItemDelete(item: *const c_void) -> i32;
    fn CFRelease(object: *const c_void);
}

const SERVICE: &str = "com.coppsary.skylight.voice";
/// Tests keep their own, away from a real sign-in.
const ACCOUNT: &str = if cfg!(test) { "test" } else { "sign-in" };
/// What the file holds; the sign-in itself is in the keychain.
const KEPT: &[u8] = b"keychain";

/// The kept item and what is in it.
fn find() -> Option<(*const c_void, Vec<u8>)> {
    let (mut length, mut data, mut item) = (0, std::ptr::null_mut(), std::ptr::null());
    let found = unsafe {
        SecKeychainFindGenericPassword(
            std::ptr::null(), SERVICE.len() as u32, SERVICE.as_ptr(), ACCOUNT.len() as u32, ACCOUNT.as_ptr(),
            &mut length, &mut data, &mut item,
        )
    };
    if found != 0 || data.is_null() {
        return None;
    }
    let out = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length as usize) }.to_vec();
    unsafe { SecKeychainItemFreeContent(std::ptr::null(), data) };
    Some((item, out))
}

/// Keeps the text in the keychain, or gets it back.
fn sealed(data: &[u8], lock: bool) -> std::io::Result<Vec<u8>> {
    let failed = || std::io::Error::other("the keychain did not allow it");
    if !lock {
        let (item, kept) = find().filter(|_| data == KEPT).ok_or_else(failed)?;
        unsafe { CFRelease(item) };
        return Ok(kept);
    }
    let length = data.len() as u32;
    let done = match find() {
        Some((item, _)) => unsafe {
            let done = SecKeychainItemModifyAttributesAndData(item, std::ptr::null(), length, data.as_ptr().cast());
            CFRelease(item);
            done
        },
        None => unsafe {
            SecKeychainAddGenericPassword(
                std::ptr::null(), SERVICE.len() as u32, SERVICE.as_ptr(), ACCOUNT.len() as u32, ACCOUNT.as_ptr(),
                length, data.as_ptr().cast(), std::ptr::null_mut(),
            )
        },
    };
    if done == 0 { Ok(KEPT.to_vec()) } else { Err(failed()) }
}

/// Keeps `data` in the keychain. The file only says that it is there.
pub(super) fn keep(path: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, sealed(data, true)?)
}

pub(super) fn kept(path: &Path) -> Option<Vec<u8>> {
    sealed(&std::fs::read(path).ok()?, false).ok()
}

/// Removes what `keep` put in the keychain.
pub(super) fn discard() {
    if let Some((item, _)) = find() {
        unsafe {
            SecKeychainItemDelete(item);
            CFRelease(item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_wakes_and_resets() {
        let wake = Wake::new().unwrap();
        wake.set();
        let start = std::time::Instant::now();
        wake.wait(Some(Duration::from_secs(5)));
        assert!(start.elapsed().as_secs() < 1);
        wake.wait(Some(Duration::from_millis(30)));
        assert!(start.elapsed().as_millis() >= 30);
    }
}
