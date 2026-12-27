//! Requests through WinHTTP.

use std::io;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

impl Handle {
    fn own(h: *mut core::ffi::c_void) -> Result<Self> {
        if h.is_null() { Err(windows::core::Error::from_thread()) } else { Ok(Self(h)) }
    }
}

/// A request that was answered. Closed in this order.
struct Answer {
    request: Handle,
    _server: Handle,
    _session: Handle,
}

impl Answer {
    /// `follow` is false to stop at an answer that leads elsewhere.
    fn to(host: &str, path: &str, form: Option<String>, follow: bool) -> Result<Self> {
        unsafe {
            let session = Handle::own(WinHttpOpen(
                w!("island-client/1.0"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0,
            ))?;
            WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 10000)?;
            let server = Handle::own(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
            let method: PCWSTR = if form.is_some() { w!("POST") } else { w!("GET") };
            let request = Handle::own(WinHttpOpenRequest(
                server.0, method, &HSTRING::from(path), None, None, std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            if !follow {
                let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
                WinHttpSetOption(Some(request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&never))?;
            }
            if form.is_some() {
                let kind: Vec<u16> = "Content-Type: application/x-www-form-urlencoded".encode_utf16().collect();
                WinHttpAddRequestHeaders(request.0, &kind, WINHTTP_ADDREQ_FLAG_ADD)?;
            }
            let form = form.unwrap_or_default();
            let body = (!form.is_empty()).then_some(form.as_ptr().cast());
            WinHttpSendRequest(request.0, None, body, form.len() as u32, form.len() as u32, 0)?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
            Ok(Self { request, _server: server, _session: session })
        }
    }

    /// The next part of the body, empty at its end.
    fn read<'a>(&self, part: &'a mut [u8]) -> Result<&'a [u8]> {
        let mut read = 0;
        unsafe { WinHttpReadData(self.request.0, part.as_mut_ptr() as _, part.len() as u32, &mut read)? };
        Ok(&part[..read as usize])
    }

    fn status(&self) -> Result<u32> {
        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let to = Some((&raw mut status).cast());
        unsafe { WinHttpQueryHeaders(self.request.0, what, None, to, &mut size, std::ptr::null_mut())? };
        Ok(status)
    }
}

pub(super) fn ask(host: &str, path: &str, form: Option<String>) -> Result<Vec<u8>> {
    let answer = Answer::to(host, path, form, true)?;
    let mut body = vec![];
    let mut part = [0u8; 8192];
    loop {
        let read = answer.read(&mut part)?;
        // Real answers are a few KB; stop anything absurd.
        if read.is_empty() || body.len() > 1 << 20 {
            return Ok(body);
        }
        body.extend_from_slice(read);
    }
}

/// Where a page that has moved is now.
pub fn moved(host: &str, path: &str) -> Result<String> {
    let answer = Answer::to(host, path, None, false)?;
    let mut text = [0u16; 2048];
    let mut size = size_of_val(&text) as u32;
    let to = Some(text.as_mut_ptr().cast());
    unsafe { WinHttpQueryHeaders(answer.request.0, WINHTTP_QUERY_LOCATION, None, to, &mut size, std::ptr::null_mut())? };
    Ok(String::from_utf16_lossy(&text[..size as usize / 2]))
}

/// Hands a whole file to `take`, part by part. Fails unless it is there and at
/// most `most` bytes long.
pub fn fetch(host: &str, path: &str, most: usize, take: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let answer = Answer::to(host, path, None, true)?;
    if answer.status()? != 200 {
        return Err(io::Error::other("not there"));
    }
    let (mut part, mut size) = (vec![0u8; 64 << 10], 0);
    loop {
        let read = answer.read(&mut part)?;
        if read.is_empty() {
            return Ok(());
        }
        size += read.len();
        if size > most {
            return Err(io::Error::other("too long"));
        }
        take(read)?;
    }
}
