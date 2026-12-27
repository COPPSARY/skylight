//! HTTPS through the system's own networking, so tokens never show up in the
//! arguments of another program.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::io;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::core::{Error, Result};

type Object = Retained<AnyObject>;

fn text(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

/// A request with the headers that everything here sends. `idle` is how long
/// the other side may say nothing, in seconds.
fn request(host: &str, path: &str, idle: f64) -> Result<Object> {
    unsafe {
        let url: Option<Object> = msg_send![class!(NSURL), URLWithString: &*text(&format!("https://{host}{path}"))];
        let url = url.ok_or_else(|| Error::new("not an address"))?;
        let request: Object = msg_send![class!(NSMutableURLRequest), requestWithURL: &*url];
        let _: () = msg_send![&*request, setTimeoutInterval: idle];
        header(&request, "User-Agent", "island-client/1.0");
        header(&request, "Accept-Language", "en");
        Ok(request)
    }
}

fn header(request: &AnyObject, name: &str, value: &str) {
    let _: () = unsafe { msg_send![request, setValue: &*text(value), forHTTPHeaderField: &*text(name)] };
}

fn method(request: &AnyObject, name: &str) {
    let _: () = unsafe { msg_send![request, setHTTPMethod: &*text(name)] };
}

struct Reply {
    status: isize,
    /// Where the answer came from, after any moves.
    address: String,
    body: Vec<u8>,
}

/// Sends `request` and waits up to `wait` for all of the answer, which may be
/// `most` bytes long.
fn exchange(request: &AnyObject, most: usize, wait: Duration) -> Result<Reply> {
    let (send, receive) = channel::<Option<Reply>>();
    let done = RcBlock::new(move |data: *mut AnyObject, response: *mut AnyObject, error: *mut AnyObject| {
        let whole = error.is_null() && !data.is_null() && !response.is_null();
        let reply = whole.then(|| unsafe {
            let length: usize = msg_send![data, length];
            let start: *const std::ffi::c_void = msg_send![data, bytes];
            let body = if length == 0 { vec![] } else { std::slice::from_raw_parts(start.cast::<u8>(), length).to_vec() };
            let status: isize = msg_send![response, statusCode];
            let url: Option<Object> = msg_send![response, URL];
            let address: Option<Retained<NSString>> = url.and_then(|u| msg_send![&*u, absoluteString]);
            Reply { status, address: address.map(|a| a.to_string()).unwrap_or_default(), body }
        });
        let _ = send.send(reply);
    });
    let task: Object = unsafe {
        // Keeps no cookies and no cache.
        let how: Object = msg_send![class!(NSURLSessionConfiguration), ephemeralSessionConfiguration];
        let session: Object = msg_send![class!(NSURLSession), sessionWithConfiguration: &*how];
        let task: Object = msg_send![&*session, dataTaskWithRequest: request, completionHandler: &*done];
        let _: () = msg_send![&*task, resume];
        let _: () = msg_send![&*session, finishTasksAndInvalidate];
        task
    };
    let start = Instant::now();
    loop {
        match receive.recv_timeout(Duration::from_millis(200)) {
            Ok(Some(reply)) if reply.body.len() <= most => return Ok(reply),
            // Looked at while it comes in, so something absurd is cut off.
            Err(RecvTimeoutError::Timeout) => {
                let got: i64 = unsafe { msg_send![&*task, countOfBytesReceived] };
                if got as u64 <= most as u64 && start.elapsed() < wait {
                    continue;
                }
                let _: () = unsafe { msg_send![&*task, cancel] };
                return Err(Error::new("no answer"));
            }
            _ => return Err(Error::new("no answer")),
        }
    }
}

pub fn ask(host: &str, path: &str, form: Option<String>) -> Result<Vec<u8>> {
    objc2::rc::autoreleasepool(|_| {
        let request = request(host, path, 10.0)?;
        if let Some(form) = form {
            let body: Object = unsafe {
                msg_send![class!(NSData), dataWithBytes: form.as_ptr().cast::<std::ffi::c_void>(), length: form.len()]
            };
            method(&request, "POST");
            let _: () = unsafe { msg_send![&*request, setHTTPBody: &*body] };
            header(&request, "Content-Type", "application/x-www-form-urlencoded");
        }
        let mut body = exchange(&request, usize::MAX, Duration::from_secs(15))?.body;
        // Real answers are a few KB; stop anything absurd.
        body.truncate(1 << 20);
        Ok(body)
    })
}

/// Where an address leads.
pub fn moved(host: &str, path: &str) -> Result<String> {
    objc2::rc::autoreleasepool(|_| {
        let request = request(host, path, 10.0)?;
        // The address is all that is wanted, not the page.
        method(&request, "HEAD");
        Ok(exchange(&request, 1 << 20, Duration::from_secs(15))?.address)
    })
}

/// Hands a whole file to `take`. Fails unless it is there and at most `most`
/// bytes long.
pub fn fetch(host: &str, path: &str, most: usize, take: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let reply = objc2::rc::autoreleasepool(|_| {
        let request = request(host, path, 20.0)?;
        // Enough for a slow line, but not forever.
        exchange(&request, most, Duration::from_secs(900))
    })
    .map_err(|_| io::Error::other("no answer"))?;
    if reply.status != 200 {
        return Err(io::Error::other("not there"));
    }
    take(&reply.body)
}
