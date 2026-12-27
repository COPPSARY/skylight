//! Small HTTPS requests. Nothing about the user or this app is in the headers.

use windows::core::Result;

#[cfg_attr(windows, path = "../windows/sources/web.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/web.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/web.rs")]
mod sys;
use sys::ask;
#[cfg(target_os = "linux")]
pub use sys::request;
pub use sys::{fetch, moved};

pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn get(host: &str, path: &str) -> Result<Vec<u8>> {
    ask(host, path, None)
}

/// Sends `fields` the way a web form does.
pub fn send(host: &str, path: &str, fields: &[(&str, &str)]) -> Result<Vec<u8>> {
    let body: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect();
    ask(host, path, Some(body.join("&")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_reserved_and_foreign_characters() {
        assert_eq!(encode("a b&c=\u{e9}"), "a%20b%26c%3D%C3%A9");
    }
}
