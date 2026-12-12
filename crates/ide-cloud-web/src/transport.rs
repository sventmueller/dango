//! How a request reaches the web services: over `ide-net` in the server, through a stand-in in tests.

use std::io;
use std::time::Duration;

use ide_net::{Answer, Service};

/// The most bytes an answer may have; a page of records stays far below it.
const ANSWER_LIMIT: u64 = 16 * 1024 * 1024;

/// Sends a JSON body to a URL and hands back whatever the server answered, error statuses included.
pub trait Transport: Send + Sync {
    /// Posts `body` to `url`; an error only when no answer came.
    fn post(&self, url: &str, body: &[u8]) -> io::Result<Answer>;

    /// Fetches `url`, such as an asset's download URL, with an answer of at most `limit` bytes; an error only when no
    /// answer came.
    fn get(&self, url: &str, limit: u64) -> io::Result<Answer> {
        let _ = (url, limit);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this transport fetches nothing",
        ))
    }
}

impl Transport for Service {
    fn post(&self, url: &str, body: &[u8]) -> io::Result<Answer> {
        let headers = [("Content-Type".to_owned(), "application/json".to_owned())];
        self.send(url, &headers, Some(body), ANSWER_LIMIT)
    }

    fn get(&self, url: &str, limit: u64) -> io::Result<Answer> {
        self.send(url, &[], None, limit)
    }
}

/// The client of `ide-net` the server talks to CloudKit with.
pub(crate) fn https() -> Service {
    Service::new("CloudKit", Duration::from_secs(20), Duration::from_secs(30))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::channel;

    use super::*;

    struct PostsOnly;

    impl Transport for PostsOnly {
        fn post(&self, _: &str, _: &[u8]) -> io::Result<Answer> {
            Ok(Answer::default())
        }
    }

    #[test]
    fn a_transport_fetches_nothing_unless_it_says_how() {
        assert_eq!(
            PostsOnly
                .post("http://127.0.0.1/", b"{}")
                .map(|answer| answer.status)
                .ok(),
            Some(0)
        );
        let refused = PostsOnly
            .get("http://127.0.0.1/asset", 10)
            .err()
            .map(|error| error.kind());
        assert_eq!(refused, Some(io::ErrorKind::Unsupported));
    }

    #[test]
    fn the_service_fetches_with_a_plain_get() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
        let url = format!("http://{}/asset", listener.local_addr().expect("has an address"));
        let (heard, request) = channel();
        std::thread::spawn(move || {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let _ = heard.send(first);
            let _ = (&stream).write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nbytes");
        });
        let answer = https().get(&url, 1024).expect("answered");
        assert_eq!((answer.status, answer.body.as_slice()), (200, b"bytes".as_slice()));
        let first = request.recv().expect("heard the request");
        assert!(first.starts_with("GET /asset "), "{first}");
    }
}
