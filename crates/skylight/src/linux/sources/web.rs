//! Requests with `ureq`.

use std::io::{self, Read};
use std::time::Duration;
use windows::core::{Error, Result};

/// Real answers are a few KB, pictures a few more; stop anything absurd.
const MOST: u64 = 4 << 20;

pub(super) fn ask(host: &str, path: &str, form: Option<String>) -> Result<Vec<u8>> {
    request(&format!("https://{host}{path}"), form)
}

/// A whole address, for artwork that players keep online.
pub fn request(url: &str, form: Option<String>) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("island-client/1.0")
        // What the service says when it refuses a sign-in is wanted.
        .http_status_as_error(form.is_none())
        .build()
        .into();
    let answer = match form {
        Some(form) => agent.post(url).content_type("application/x-www-form-urlencoded").send(form),
        None => agent.get(url).call(),
    };
    let mut answer = answer.map_err(Error::new)?;
    answer.body_mut().with_config().limit(MOST).read_to_vec().map_err(Error::new)
}

/// Where an address leads, without going there.
pub fn moved(host: &str, path: &str) -> Result<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("island-client/1.0")
        .https_only(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .build()
        .into();
    let answer = agent.get(format!("https://{host}{path}")).call().map_err(Error::new)?;
    let to = answer.headers().get("location").and_then(|l| l.to_str().ok());
    to.map(Into::into).ok_or_else(|| Error::new("leads nowhere"))
}

/// Hands a whole file to `take`, part by part. Fails unless it is there and at
/// most `most` bytes long.
pub fn fetch(host: &str, path: &str, most: usize, take: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        // Enough for a slow line, but not forever.
        .timeout_global(Some(Duration::from_secs(900)))
        .user_agent("island-client/1.0")
        .https_only(true)
        .build()
        .into();
    let mut answer = agent.get(format!("https://{host}{path}")).call().map_err(io::Error::other)?;
    let mut body = answer.body_mut().as_reader();
    let (mut part, mut size) = (vec![0u8; 64 << 10], 0);
    loop {
        let read = body.read(&mut part)?;
        if read == 0 {
            return Ok(());
        }
        size += read;
        if size > most {
            return Err(io::Error::other("too long"));
        }
        take(&part[..read])?;
    }
}
