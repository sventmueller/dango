//! The part of HTTP/1.1 the exit understands: one request per connection with a body of a stated length, read within
//! limits. Whatever could be read in two ways is refused, so nothing is smuggled past the exit's checks.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

const HEAD: usize = 64 * 1024;
const HEADERS: usize = 100;
/// The longest request, which holds a whole conversation with its pictures.
pub(super) const BODY: usize = 32 * 1024 * 1024;

/// A connection from inside the hull.
pub(super) trait Line: Read + Write + Send + 'static {
    fn wait(&self, read: Duration) -> io::Result<()>;
    fn wait_writing(&self, write: Duration) -> io::Result<()>;
    /// A second hold on the same connection.
    fn twin(&self) -> io::Result<Self>
    where
        Self: Sized;
    /// Ends the connection for every hold on it.
    fn shut(&self) -> io::Result<()>;
}

impl Line for TcpStream {
    fn wait(&self, read: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(read))
    }

    fn wait_writing(&self, write: Duration) -> io::Result<()> {
        self.set_write_timeout(Some(write))
    }

    fn twin(&self) -> io::Result<Self> {
        self.try_clone()
    }

    fn shut(&self) -> io::Result<()> {
        self.shutdown(Shutdown::Both)
    }
}

impl Line for UnixStream {
    fn wait(&self, read: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(read))
    }

    fn wait_writing(&self, write: Duration) -> io::Result<()> {
        self.set_write_timeout(Some(write))
    }

    fn twin(&self) -> io::Result<Self> {
        self.try_clone()
    }

    fn shut(&self) -> io::Result<()> {
        self.shutdown(Shutdown::Both)
    }
}

/// Why a request was not read.
#[derive(Debug)]
pub(super) enum Unread {
    /// It is answered with this status.
    Status(u16, &'static str),
    /// Nobody is there to answer.
    Gone,
}

impl From<io::Error> for Unread {
    fn from(error: io::Error) -> Unread {
        match error.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Unread::Status(408, "the request took too long"),
            _ => Unread::Gone,
        }
    }
}

#[derive(Debug)]
pub(super) struct Head {
    pub(super) method: String,
    /// The path without its query, which no request to a model needs.
    pub(super) path: String,
    headers: Vec<(String, String)>,
    /// What came of the body with the head.
    begun: Vec<u8>,
}

impl Head {
    /// The values of the headers called `name`, which is in lower case.
    pub(super) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        (self.headers.iter())
            .filter(move |(own, _)| own == name)
            .map(|(_, value)| value.as_str())
    }

    /// What came after the head with it.
    pub(super) fn begun(&self) -> &[u8] {
        &self.begun
    }
}

/// A request to a proxy, whose target is a host rather than a path.
#[derive(Debug)]
pub(super) struct Asked {
    pub(super) head: Head,
    pub(super) target: String,
}

/// Reads up to `buffer` of `line`, waiting no longer than `until` whatever trickles in.
fn read_some(line: &mut impl Line, buffer: &mut [u8], until: Instant) -> io::Result<usize> {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    line.wait(left)?;
    line.read(buffer)
}

pub(super) fn head(line: &mut impl Line, until: Instant) -> Result<Head, Unread> {
    let (text, begun) = head_text(line, until)?;
    parsed(&text, begun).ok_or_else(malformed)
}

/// The head of a request to a proxy.
pub(super) fn asked(line: &mut impl Line, until: Instant) -> Result<Asked, Unread> {
    let (text, begun) = head_text(line, until)?;
    let is_plain = |b: u8| b.is_ascii_alphanumeric() || b"/-_.:".contains(&b);
    let (head, target) = split(&text, begun).ok_or_else(malformed)?;
    if !target.bytes().all(is_plain) {
        return Err(malformed());
    }
    Ok(Asked { head, target })
}

fn head_text(line: &mut impl Line, until: Instant) -> Result<(String, Vec<u8>), Unread> {
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 8 * 1024];
    let end = loop {
        let read = read_some(line, &mut buffer, until)?;
        if read == 0 {
            return Err(Unread::Gone);
        }
        let from = bytes.len().saturating_sub(3);
        bytes.extend_from_slice(buffer.get(..read).unwrap_or_default());
        let unseen = bytes.get(from..).unwrap_or_default();
        if let Some(at) = unseen.windows(4).position(|four| four == b"\r\n\r\n") {
            break from + at;
        }
        if bytes.len() > HEAD {
            return Err(Unread::Status(431, "the head is too long"));
        }
    };
    let begun = bytes.split_off(end + 4);
    bytes.truncate(end);
    let text = String::from_utf8(bytes).map_err(|_| malformed())?;
    Ok((text, begun))
}

fn malformed() -> Unread {
    Unread::Status(400, "this is no request")
}

fn parsed(text: &str, begun: Vec<u8>) -> Option<Head> {
    let (head, target) = split(text, begun)?;
    let path = target.split(['?', '#']).next()?;
    let is_plain = |b: u8| b.is_ascii_alphanumeric() || b"/-_.".contains(&b);
    (target.starts_with('/') && path.bytes().all(is_plain)).then(|| Head {
        path: path.to_owned(),
        ..head
    })
}

/// The head `text` is, without its path, and the target it names.
fn split(text: &str, begun: Vec<u8>) -> Option<(Head, String)> {
    let mut lines = text.split("\r\n");
    let mut words = lines.next()?.split(' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    if words.next().is_some() || version != "HTTP/1.1" {
        return None;
    }
    let mut headers = Vec::new();
    for line in lines {
        let (name, value) = line.split_once(':')?;
        let is_name = !name.is_empty() && (name.bytes()).all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
        if !is_name || value.chars().any(|c| c.is_control() && c != '\t') || headers.len() == HEADERS {
            return None;
        }
        headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
    }
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let head = Head {
        method: method.to_owned(),
        path: String::new(),
        headers,
        begun,
    };
    Some((head, target.to_owned()))
}

/// The body that belongs to `head`.
pub(super) fn body(line: &mut impl Line, head: &mut Head, until: Instant) -> Result<Vec<u8>, Unread> {
    if head.all("transfer-encoding").next().is_some() {
        return Err(Unread::Status(411, "a request has to state its length"));
    }
    if head.all("content-encoding").any(|coding| coding != "identity") {
        return Err(Unread::Status(415, "a request has to come unpacked"));
    }
    let lengths: Vec<&str> = head.all("content-length").collect();
    let length = match lengths.as_slice() {
        [] => 0,
        [one] if one.bytes().all(|b| b.is_ascii_digit()) => one.parse().map_err(|_| malformed())?,
        _ => return Err(malformed()),
    };
    if length > BODY {
        return Err(Unread::Status(413, "the request is too long"));
    }
    let mut bytes = std::mem::take(&mut head.begun);
    let mut buffer = vec![0_u8; 64 * 1024];
    while bytes.len() < length {
        let read = read_some(line, &mut buffer, until)?;
        if read == 0 {
            return Err(Unread::Gone);
        }
        bytes.extend_from_slice(buffer.get(..read).unwrap_or_default());
    }
    bytes.truncate(length);
    Ok(bytes)
}

/// Writes a whole answer of type `kind`.
pub(super) fn answer(line: &mut impl Line, status: u16, kind: &str, body: &[u8]) -> io::Result<()> {
    let length = body.len();
    let head = format!(
        "HTTP/1.1 {status} {}\r\ncontent-type: {kind}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n",
        reason(status)
    );
    line.write_all(head.as_bytes())?;
    line.write_all(body)?;
    line.flush()
}

/// An answer that is passed on as it comes. One that breaks off lacks its last chunk, so nobody takes it for whole.
pub(super) struct Stream<'a, L: Line>(&'a mut L);

impl<'a, L: Line> Stream<'a, L> {
    pub(super) fn begin(line: &'a mut L, kind: &str) -> io::Result<Stream<'a, L>> {
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n"
        );
        line.write_all(head.as_bytes())?;
        Ok(Stream(line))
    }

    pub(super) fn send(&mut self, part: &[u8]) -> io::Result<()> {
        if part.is_empty() {
            return Ok(());
        }
        let mut chunk = format!("{:x}\r\n", part.len()).into_bytes();
        chunk.extend_from_slice(part);
        chunk.extend_from_slice(b"\r\n");
        self.0.write_all(&chunk)?;
        self.0.flush()
    }

    pub(super) fn end(self) -> io::Result<()> {
        self.0.write_all(b"0\r\n\r\n")?;
        self.0.flush()
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        429 => "Too Many Requests",
        502 => "Bad Gateway",
        _ => "Status",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the exit reads of `sent`: the method, the path and the body.
    fn read(sent: &[u8]) -> Result<(String, String, Vec<u8>), Option<u16>> {
        let (mut inside, mut line) = UnixStream::pair().unwrap();
        let sent = sent.to_vec();
        let writing = std::thread::spawn(move || {
            // The reader may refuse and close before all of it is written.
            let _ = inside.write_all(&sent);
        });
        let until = Instant::now() + Duration::from_secs(10);
        let read = head(&mut line, until).and_then(|mut head| {
            let body = body(&mut line, &mut head, until)?;
            Ok((head.method, head.path, body))
        });
        drop(line);
        writing.join().unwrap();
        read.map_err(|why| match why {
            Unread::Status(status, _) => Some(status),
            Unread::Gone => None,
        })
    }

    #[test]
    fn a_request_is_read_with_its_body_and_without_its_query() {
        let read = read(b"POST /v1/messages?beta=true HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\n{}more").unwrap();
        assert_eq!(read, ("POST".into(), "/v1/messages".into(), b"{}".to_vec()));
    }

    #[test]
    fn what_can_be_read_in_two_ways_or_is_too_long_is_refused() {
        let long = format!("GET / HTTP/1.1\r\na: {}\r\n\r\n", "x".repeat(HEAD + 9000));
        let many = format!("GET / HTTP/1.1\r\n{}\r\n", "a: b\r\n".repeat(HEADERS + 1));
        for (sent, status) in [
            (
                "POST / HTTP/1.1\r\ncontent-length: 1\r\ncontent-length: 2\r\n\r\nab",
                Some(400),
            ),
            ("POST / HTTP/1.1\r\ncontent-length: +1\r\n\r\na", Some(400)),
            (
                "POST / HTTP/1.1\r\ncontent-length: 99999999999999999999999\r\n\r\n",
                Some(400),
            ),
            ("POST / HTTP/1.1\r\ncontent-length: 99999999999\r\n\r\n", Some(413)),
            (
                "POST / HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n",
                Some(411),
            ),
            ("POST / HTTP/1.1\r\ncontent-encoding: gzip\r\n\r\n", Some(415)),
            ("POST http://evil.example/ HTTP/1.1\r\n\r\n", Some(400)),
            ("CONNECT evil.example:443 HTTP/1.1\r\n\r\n", Some(400)),
            ("POST /a%2f..  HTTP/1.1\r\n\r\n", Some(400)),
            ("POST / HTTP/1.0\r\n\r\n", Some(400)),
            ("GET / HTTP/1.1\r\na: b\n c: d\r\n\r\n", Some(400)),
            ("GET / HTTP/1.1\r\n folded: x\r\n\r\n", Some(400)),
            ("\r\n\r\n", Some(400)),
            ("GET / HT", None),
            ("POST / HTTP/1.1\r\ncontent-length: 9\r\n\r\nshort", None),
            (&many, Some(400)),
            (&long, Some(431)),
        ] {
            let start: String = sent.chars().take(60).collect();
            assert_eq!(read(sent.as_bytes()).unwrap_err(), status, "{start:?}");
        }
        assert_eq!(read(b"GET /\xff HTTP/1.1\r\n\r\n").unwrap_err(), Some(400));
    }

    #[test]
    fn a_request_that_trickles_in_is_given_up() {
        let (_inside, mut line) = UnixStream::pair().unwrap();
        let read = head(&mut line, Instant::now() + Duration::from_millis(20));
        assert!(matches!(read, Err(Unread::Status(408, _))), "{read:?}");
    }
}
