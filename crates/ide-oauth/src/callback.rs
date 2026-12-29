//! The one-shot listener on the loopback address a sign-in's browser comes back to.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use crate::{Halt, form};

/// The most of the browser's request line that is read; the callback's is a few hundred bytes.
const REQUEST_LINE_LIMIT: u64 = 16 * 1024;

/// What the browser brought back.
#[derive(Clone, PartialEq, Eq)]
pub struct Returned {
    pub code: String,
    /// The issuer that answered, where it names itself (RFC 9207).
    pub issuer: Option<String>,
}

impl std::fmt::Debug for Returned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Returned")
            .field("issuer", &self.issuer)
            .finish_non_exhaustive()
    }
}

pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

/// Listens on the loopback `port` for the browser's return.
pub fn listen(port: u16) -> Result<TcpListener, Halt> {
    TcpListener::bind(("127.0.0.1", port)).map_err(|e| match e.kind() {
        ErrorKind::AddrInUse => Halt::PortInUse(port),
        _ => Halt::Refused(e.to_string()),
    })
}

/// Waits on `listener` for the browser to come back to `/callback`, shows it `page`, and gives the code, once its
/// state is `state`; other paths, such as a favicon, get a 404.
pub fn callback(
    listener: &TcpListener,
    state: &str,
    timeout: Duration,
    cancelled: &dyn Fn() -> bool,
    page: &str,
) -> Result<Returned, Halt> {
    listener
        .set_nonblocking(true)
        .map_err(|e| Halt::Refused(e.to_string()))?;
    let deadline = Instant::now() + timeout;
    loop {
        if cancelled() {
            return Err(Halt::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Halt::Expired);
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(result) = answer_browser(stream, state, page) {
                    return result;
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(Halt::Refused(e.to_string())),
        }
    }
}

fn request_line(stream: &TcpStream) -> std::io::Result<String> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    // Any local program can connect to the port; a request line without an end must not fill the memory.
    BufReader::new(stream).take(REQUEST_LINE_LIMIT).read_line(&mut line)?;
    Ok(line)
}

/// Reads one request; `None` when it is not the callback.
fn answer_browser(stream: TcpStream, state: &str, page: &str) -> Option<Result<Returned, Halt>> {
    let line = match request_line(&stream) {
        Ok(line) => line,
        // Browsers open connections ahead of need and leave them silent.
        Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return None,
        Err(error) => {
            ide_core::diag::report("reading the browser's return from a sign-in", error);
            return None;
        }
    };
    let target = line.split_whitespace().nth(1).unwrap_or("");
    let mut out = stream;
    let Some(query) = target.strip_prefix("/callback?") else {
        let _ = out.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return None;
    };
    let body = format!("<!doctype html><meta charset=utf-8><p>{page}</p>");
    let _ = out.write_all(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
    let get = |name: &str| form::query(query, name);
    Some(if get("state").as_deref() != Some(state) {
        Err(Halt::StateMismatch)
    } else if let Some(error) = get("error") {
        Err(if error == "access_denied" {
            Halt::Denied
        } else {
            Halt::Refused(error)
        })
    } else {
        let issuer = get("iss");
        (get("code").map(|code| Returned { code, issuer })).ok_or(Halt::Refused("no code".into()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_line_without_an_end_is_cut_off_and_the_real_callback_still_counts() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let browser = std::thread::spawn(move || {
            let mut flood = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let _ = flood.write_all(&vec![b'x'; 64 * 1024]);
            let mut real = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let _ = real.write_all(b"GET /callback?code=c0de&state=s1&iss=https%3A%2F%2Fa.example HTTP/1.1\r\n\r\n");
            let mut answer = String::new();
            let _ = real.read_to_string(&mut answer);
            drop(flood);
            answer
        });
        let started = Instant::now();
        let code = callback(&listener, "s1", Duration::from_secs(30), &|| false, "done");
        let back = code.expect("came back");
        assert_eq!(
            (back.code.as_str(), back.issuer.as_deref()),
            ("c0de", Some("https://a.example"))
        );
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "the endless line held the login for {:?}",
            started.elapsed()
        );
        assert!(browser.join().unwrap().contains("200 OK"));
    }
}
