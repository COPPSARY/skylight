//! The chat app's named pipe, and keeping its sign-in with Windows.

use super::frames;
use crate::sources::media::{decode, Art};
use serde_json::Value;
use windows::core::{Error, Result, HSTRING};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;

/// Wakes the worker from another thread.
#[derive(Clone)]
pub(super) struct Wake(isize);

impl Wake {
    pub(super) fn new() -> Result<Self> {
        Ok(Self(unsafe { CreateEventW(None, false, false, None)? }.0 as isize))
    }
    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as _)
    }
    pub(super) fn set(&self) {
        let _ = unsafe { SetEvent(self.handle()) };
    }
    /// Sleeps until set, or for `time`.
    pub(super) fn wait(&self, time: Option<std::time::Duration>) {
        let time = time.map_or(INFINITE, |t| t.as_millis() as u32);
        unsafe { WaitForSingleObject(self.handle(), time) };
    }
}

pub(super) fn thread_setup() {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
}

pub(super) fn random(bytes: &mut [u8]) {
    let _ = unsafe { BCryptGenRandom(None, bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
}

pub(crate) fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hash = [0u8; 32];
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) };
    hash
}

pub(super) fn picture(bytes: &[u8], side: u32) -> Result<Art> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    decode(&RandomAccessStreamReference::CreateFromStream(&stream)?.into(), side)
}

pub(super) fn keep(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, sealed(data, true)?)
}

pub(super) fn kept(path: &std::path::Path) -> Option<Vec<u8>> {
    sealed(&std::fs::read(path).ok()?, false).ok()
}

/// Encrypts or decrypts with the key Windows keeps for the user.
pub(super) fn sealed(data: &[u8], lock: bool) -> Result<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as _ };
    let mut to = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if lock {
            CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)?;
        } else {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)?;
        }
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(to.pbData as _)));
        Ok(out)
    }
}

/// The chat app's local pipe. Reads wait together with wishes from the
/// island, so nothing here has to look again and again.
pub(super) struct Pipe {
    file: HANDLE,
    over: Box<OVERLAPPED>,
    part: Box<[u8; 16384]>,
    reading: bool,
    got: Vec<u8>,
    sent: HANDLE,
}

impl Pipe {
    pub(super) fn open() -> Result<Self> {
        for i in 0..10 {
            let name = HSTRING::from(format!(r"\\.\pipe\discord-ipc-{i}"));
            let file = unsafe {
                CreateFileW(
                    &name, (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING,
                    // The other side must not act in the user's name.
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, None,
                )
            };
            if let Ok(file) = file {
                let event = || unsafe { CreateEventW(None, true, false, None) };
                let over = Box::new(OVERLAPPED { hEvent: event()?, ..Default::default() });
                return Ok(Self { file, over, part: Box::new([0; 16384]), reading: false, got: vec![], sent: event()? });
            }
        }
        Err(Error::from(ERROR_FILE_NOT_FOUND))
    }

    /// Process that owns the other end.
    pub(super) fn owner(&self) -> Option<u32> {
        let mut pid = 0;
        unsafe { GetNamedPipeServerProcessId(self.file, &mut pid) }.ok()?;
        Some(pid)
    }

    pub(super) fn send(&mut self, op: u32, m: &Value) -> Result<()> {
        let text = m.to_string();
        let mut raw = op.to_le_bytes().to_vec();
        raw.extend((text.len() as u32).to_le_bytes());
        raw.extend(text.as_bytes());
        let mut over = OVERLAPPED { hEvent: self.sent, ..Default::default() };
        unsafe {
            match WriteFile(self.file, Some(&raw), None, Some(&mut over)) {
                Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => return Err(e),
                _ => {}
            }
            let mut n = 0;
            GetOverlappedResult(self.file, &over, &mut n, true)
        }
    }

    /// Sleeps until messages arrive or `wake` is set.
    pub(super) fn wait(&mut self, wake: &Wake) -> Result<Vec<(u32, Value)>> {
        unsafe {
            if !self.reading {
                match ReadFile(self.file, Some(&mut self.part[..]), None, Some(&mut *self.over)) {
                    Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => return Err(e),
                    _ => self.reading = true,
                }
            }
            if WaitForMultipleObjects(&[self.over.hEvent, wake.handle()], false, INFINITE) != WAIT_OBJECT_0 {
                return Ok(vec![]);
            }
            self.reading = false;
            let mut n = 0;
            GetOverlappedResult(self.file, &*self.over, &mut n, false)?;
            self.got.extend_from_slice(&self.part[..n as usize]);
        }
        frames(&mut self.got).ok_or(Error::from(ERROR_INVALID_DATA))
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            if self.reading {
                // Windows must be done with the buffer before it goes.
                let _ = CancelIoEx(self.file, Some(&*self.over));
                let _ = GetOverlappedResult(self.file, &*self.over, &mut 0, true);
            }
            for h in [self.file, self.over.hEvent, self.sent] {
                let _ = CloseHandle(h);
            }
        }
    }
}
