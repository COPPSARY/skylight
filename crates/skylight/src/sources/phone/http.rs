//! As much of HTTP as the browser of a phone needs. Whatever comes in may be
//! from anybody on the network, so nothing here may fail on it: the program
//! would end.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// Most bytes and lines before the body of a request.
const HEAD: usize = 8 * 1024;
const LINES: usize = 64;
/// Most bytes of a request that is read at once.
pub const SMALL: u64 = 16 * 1024;
/// How long the start of a request may take in all, and how long nothing may come.
const HURRY: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_secs(20);

/// The start of a request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub method: String,
    pub path: String,
    pub query: String,
    /// Bytes that follow.
    pub long: u64,
    pub sign: String,
    pub agent: String,
    /// It sends the rest only once it is told to.
    pub waits: bool,
}

impl Head {
    /// A value of the query. They are all plain, so nothing is decoded.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.query.split('&').find_map(|part| part.split_once('=').filter(|(k, _)| *k == name)).map(|(_, v)| v)
    }

    pub fn number(&self, name: &str) -> Option<u64> {
        self.value(name)?.parse().ok()
    }
}

/// Not a request that is answered here.
#[derive(Debug, PartialEq)]
pub struct Bad;

/// Reads the start of a request, and gives how long it was. None if there is
/// more to come.
fn parse(bytes: &[u8]) -> Result<Option<(Head, usize)>, Bad> {
    let mut lines = [httparse::EMPTY_HEADER; LINES];
    let mut request = httparse::Request::new(&mut lines);
    let end = match request.parse(bytes) {
        Ok(httparse::Status::Complete(end)) => end,
        Ok(httparse::Status::Partial) if bytes.len() < HEAD => return Ok(None),
        _ => return Err(Bad),
    };
    let (Some(method), Some(target)) = (request.method, request.path) else { return Err(Bad) };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut head = Head { method: method.into(), path: path.into(), query: query.into(), ..Default::default() };
    let mut long = None;
    for line in request.headers.iter() {
        let value = std::str::from_utf8(line.value).unwrap_or_default().trim();
        match line.name.to_ascii_lowercase().as_str() {
            "content-length" => {
                // Two of them could be read in two ways.
                if long.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Bad);
                }
                long = Some(value.parse().map_err(|_| Bad)?);
            }
            "transfer-encoding" => return Err(Bad),
            "x-skylight" => head.sign = value.into(),
            "user-agent" => head.agent = value.into(),
            "expect" => head.waits = value.eq_ignore_ascii_case("100-continue"),
            _ => {}
        }
    }
    head.long = long.unwrap_or(0);
    Ok(Some((head, end)))
}

/// What follows the start of a request, and not a byte more.
pub struct Body<'a> {
    stream: &'a TcpStream,
    /// Came together with the start.
    first: Vec<u8>,
    used: usize,
    left: u64,
}

impl Read for Body<'_> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        let room = to.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let Some(to) = to.get_mut(..room).filter(|t| !t.is_empty()) else { return Ok(0) };
        let first = self.first.get(self.used..).unwrap_or_default();
        let n = if first.is_empty() {
            self.stream.read(to)?
        } else {
            let mut first = first;
            let n = first.read(to)?;
            self.used += n;
            n
        };
        self.left = self.left.saturating_sub(n as u64);
        Ok(n)
    }
}

impl Body<'_> {
    /// All of it, if it is small, complete and here soon. Whoever sends it has
    /// not shown the key yet, so it must not keep a place for long.
    pub fn all(&mut self) -> Option<Vec<u8>> {
        self.all_within(HURRY)
    }

    fn all_within(&mut self, time: Duration) -> Option<Vec<u8>> {
        if self.left > SMALL {
            return None;
        }
        let (mut all, mut part, from) = (vec![], [0; 2048], Instant::now());
        while self.left > 0 {
            let rest = time.checked_sub(from.elapsed()).filter(|r| !r.is_zero())?;
            self.stream.set_read_timeout(Some(rest)).ok()?;
            match self.read(&mut part) {
                Ok(0) => return None,
                Ok(n) => all.extend_from_slice(part.get(..n)?),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        Some(all)
    }
}

/// Waits for a request.
pub fn read(stream: &TcpStream) -> Option<(Head, Body<'_>)> {
    stream.set_read_timeout(Some(HURRY)).ok()?;
    stream.set_write_timeout(Some(QUIET)).ok()?;
    let (mut got, mut part, from) = (vec![], [0; 2048], Instant::now());
    let mut stream_in = stream;
    loop {
        match parse(&got) {
            Ok(Some((head, end))) => {
                stream.set_read_timeout(Some(QUIET)).ok()?;
                if head.waits && head.long > 0 {
                    stream_in.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").ok()?;
                }
                let (first, left) = (got.split_off(end), head.long);
                return Some((head, Body { stream, first, used: 0, left }));
            }
            Ok(None) if from.elapsed() < HURRY => {}
            _ => return None,
        }
        match stream_in.read(&mut part) {
            Ok(0) => return None,
            Ok(n) => got.extend_from_slice(part.get(..n)?),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// Answers, and ends the connection.
pub fn answer(mut stream: &TcpStream, status: u16, kind: &str, more: &str, body: &[u8]) {
    let said = match status {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        503 => "Service Unavailable",
        507 => "Insufficient Storage",
        _ => "Bad Request",
    };
    let head = format!(
        "HTTP/1.1 {status} {said}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n{more}\r\n",
        body.len(),
    );
    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
    // It knows how long the answer is, and hangs up by itself. Closed before that, or
    // with something unread, it may never see the answer.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let (mut rest, from) = ([0; 4096], Instant::now());
    while from.elapsed() < Duration::from_secs(1) && stream.read(&mut rest).is_ok_and(|n| n > 0) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_read_once_it_is_whole() {
        let text = b"PUT /part?id=3&at=8388608 HTTP/1.1\r\nHost: a\r\nContent-Length: 5\r\nX-Skylight: 7.ab\r\nUser-Agent: iPhone\r\n\r\nhello";
        let start = text.len() - 5;
        for n in 0..start {
            assert_eq!(parse(&text[..n]), Ok(None), "{n}");
        }
        let (head, end) = parse(text).unwrap().unwrap();
        assert_eq!((head.method.as_str(), head.path.as_str(), head.long, end), ("PUT", "/part", 5, start));
        assert_eq!((head.number("id"), head.number("at"), head.number("a")), (Some(3), Some(8388608), None));
        assert_eq!((head.sign.as_str(), head.agent.as_str(), head.waits), ("7.ab", "iPhone", false));
    }

    #[test]
    fn a_body_that_trickles_is_given_up() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut from = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (to, _) = listener.accept().unwrap();
        from.write_all(b"POST /hello HTTP/1.1\r\nContent-Length: 40\r\n\r\n").unwrap();
        // Often enough that no single read waits long.
        std::thread::spawn(move || {
            while from.write_all(b"a").is_ok() {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let (_, mut body) = read(&to).unwrap();
        let since = Instant::now();
        assert_eq!(body.all_within(Duration::from_millis(300)), None);
        assert!(since.elapsed() < Duration::from_millis(1500));
    }

    #[test]
    fn what_is_odd_is_refused_and_never_fails() {
        let with = |lines: &str| format!("POST / HTTP/1.1\r\n{lines}\r\n").into_bytes();
        for lines in [
            "Content-Length: 1\r\nContent-Length: 2\r\n", "Content-Length: -1\r\n", "Content-Length: +1\r\n", "Content-Length: 1e3\r\n",
            "Content-Length: 99999999999999999999999\r\n", "Transfer-Encoding: chunked\r\n", "no colon\r\n",
        ] {
            assert_eq!(parse(&with(lines)), Err(Bad), "{lines}");
        }
        assert_eq!(parse(&with(&"A: b\r\n".repeat(LINES + 1))), Err(Bad));
        assert_eq!(parse(&vec![b'A'; HEAD]), Err(Bad));
        assert_eq!(parse(b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc"), Err(Bad));
        // Anything at all, in every length.
        let mut odd = 7u32;
        let noise: Vec<u8> = (0..4000).map(|_| { odd = odd.wrapping_mul(1_103_515_245).wrapping_add(12_345); (odd >> 16) as u8 }).collect();
        for n in 0..noise.len() {
            let _ = parse(&noise[n..]);
        }
        let head = Head { query: "id&=&id=&at=x&at==".into(), ..Default::default() };
        assert_eq!((head.number("id"), head.number("at"), head.value("")), (None, None, Some("")));
    }
}
