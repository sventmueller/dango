//! The way out of a session that works with a subscription (docs/phase-42.md, E651): the agent holds its own sign-in
//! and speaks to its vendor encrypted, so the server sees only which host it wants and lets it reach no other.

use std::collections::HashMap;
use std::io::{self, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use ide_core::LockRepairing;

use super::http::{self, Line};
use super::{Door, Serves, accept, refuse, refuse_unread, same, spawn, unblock};

const HEAD: Duration = Duration::from_secs(5);
const REACHING: Duration = Duration::from_secs(15);
/// The longest silence of either side, which a model keeps while it thinks.
const SILENCE: Duration = Duration::from_secs(600);
/// The most connections of one session, as an agent whose sign-in ended asks again without end.
const MOST: usize = 400;
/// The name an agent gives beside the session's secret.
pub(crate) const USER: &str = "session";

pub(crate) struct Tunnel {
    door: Door,
    shared: Arc<Shared>,
}

struct Shared {
    hosts: &'static [&'static str],
    /// `USER:secret` as a proxy is told it.
    basic: String,
    secret: String,
    port: u16,
    closed: AtomicBool,
    connections: AtomicUsize,
    reached: AtomicUsize,
    /// The lines to the vendor that are open, which end with the session.
    open: Mutex<HashMap<usize, TcpStream>>,
}

const OPEN: &str = "the lines to a vendor";

impl Tunnel {
    /// Opens a way to `hosts` alone, at `socket` or on a free port of the loopback address, for who shows `secret`.
    pub(crate) fn open(hosts: &'static [&'static str], secret: String, socket: Option<&Path>) -> io::Result<Tunnel> {
        Tunnel::open_to(hosts, 443, secret, socket)
    }

    fn open_to(hosts: &'static [&'static str], port: u16, secret: String, socket: Option<&Path>) -> io::Result<Tunnel> {
        if secret.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let shared = Arc::new(Shared {
            hosts,
            basic: BASE64_STANDARD.encode(format!("{USER}:{secret}")),
            secret,
            port,
            closed: AtomicBool::new(false),
            connections: AtomicUsize::new(0),
            reached: AtomicUsize::new(0),
            open: Mutex::default(),
        });
        let accepting = Arc::clone(&shared);
        let door = if let Some(path) = socket {
            let listener = UnixListener::bind(path)?;
            spawn(move || accept(&accepting, || listener.accept().map(|(line, _)| line)))?;
            Door::Socket(path.to_path_buf())
        } else {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let port = listener.local_addr()?.port();
            spawn(move || accept(&accepting, || listener.accept().map(|(line, _)| line)))?;
            Door::Port(port)
        };
        Ok(Tunnel { door, shared })
    }

    pub(crate) fn door(&self) -> &Door {
        &self.door
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        for line in self.shared.open.lock_repairing(OPEN, |_| {}).values() {
            // One that ended by itself is shut already.
            let _shut = line.shutdown(Shutdown::Both);
        }
        unblock(&self.door);
    }
}

impl Serves for Shared {
    fn closed(&self) -> &AtomicBool {
        &self.closed
    }

    fn connections(&self) -> &AtomicUsize {
        &self.connections
    }

    fn serve(&self, line: &mut impl Line) -> io::Result<()> {
        line.wait_writing(SILENCE)?;
        let asked = match http::asked(line, Instant::now() + HEAD) {
            Ok(asked) => asked,
            Err(unread) => return refuse_unread(line, &unread),
        };
        let shown = asked.head.all("proxy-authorization").any(|value| {
            let basic = value.strip_prefix("Basic ").unwrap_or_default();
            same(basic.as_bytes(), self.basic.as_bytes())
        });
        // The look at the hull knows nothing of proxies.
        let looks = (asked.head.all("x-api-key")).any(|shown| same(shown.as_bytes(), self.secret.as_bytes()));
        match (asked.head.method.as_str(), asked.target.as_str()) {
            ("GET", "/v1/models") if looks => http::answer(line, 200, "application/json", b"{}"),
            ("CONNECT", target) if shown => match self.host(target) {
                Some(host) => self.pass(line, host, asked.head.begun()),
                None => refuse(line, 403, "this session reaches nothing but its model"),
            },
            _ => refuse(line, 403, "this is not the session's secret"),
        }
    }
}

impl Shared {
    /// The host of `target` where the session may reach it.
    fn host(&self, target: &str) -> Option<&'static str> {
        let (host, port) = target.rsplit_once(':')?;
        let known = self.hosts.iter().find(|known| known.eq_ignore_ascii_case(host))?;
        (port == "443").then_some(*known)
    }

    fn pass(&self, line: &mut impl Line, host: &str, begun: &[u8]) -> io::Result<()> {
        let number = self.reached.fetch_add(1, Ordering::SeqCst);
        if number >= MOST {
            return refuse(line, 403, "this session has used up what it may ask of its model");
        }
        let mut outside = match reach(host, self.port) {
            Ok(outside) => outside,
            Err(error) => {
                ide_core::diag::report("reaching the vendor of a limited session's agent", error);
                return refuse(line, 502, "the model does not answer");
            }
        };
        (self.open.lock_repairing(OPEN, |_| {})).insert(number, outside.try_clone()?);
        let _listed = Listed(self, number);
        // The session may have ended before the line was in the list.
        if self.closed.load(Ordering::SeqCst) {
            return Ok(());
        }
        outside.set_read_timeout(Some(SILENCE))?;
        outside.set_write_timeout(Some(SILENCE))?;
        line.wait(SILENCE)?;
        line.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
        line.flush()?;
        outside.write_all(begun)?;
        let (mut answers, mut back) = (outside.try_clone()?, line.twin()?);
        std::thread::scope(|scope| {
            let answering = std::thread::Builder::new().name("model-exit".into());
            answering.spawn_scoped(scope, move || {
                let _ended = io::copy(&mut answers, &mut back);
                let _closed = (back.shut(), answers.shutdown(Shutdown::Both));
            })?;
            let sent = io::copy(line, &mut outside);
            // The vendor may still answer what was asked before the agent stopped asking.
            let _closed = outside.shutdown(Shutdown::Write);
            sent.map(drop)
        })
    }
}

/// Takes a line out of the list once it ended.
struct Listed<'a>(&'a Shared, usize);

impl Drop for Listed<'_> {
    fn drop(&mut self) {
        self.0.open.lock_repairing(OPEN, |_| {}).remove(&self.1);
    }
}

fn reach(host: &str, port: u16) -> io::Result<TcpStream> {
    let mut failed = io::Error::from(io::ErrorKind::NotFound);
    let addresses: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
    for address in addresses {
        match TcpStream::connect_timeout(&address, REACHING) {
            Ok(stream) => return Ok(stream),
            Err(error) => failed = error,
        }
    }
    Err(failed)
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    const SECRET: &str = "one-time";

    /// What a tunnel to `localhost` at `port` answers to `request`, with what follows it.
    fn sent(tunnel: &Tunnel, request: &str) -> String {
        let Door::Port(port) = tunnel.door() else {
            panic!("a port was asked for");
        };
        let mut line = TcpStream::connect((Ipv4Addr::LOCALHOST, *port)).unwrap();
        line.write_all(request.as_bytes()).unwrap();
        line.shutdown(Shutdown::Write).unwrap();
        let mut answer = String::new();
        line.read_to_string(&mut answer).unwrap();
        answer
    }

    fn connect(host: &str, secret: &str) -> String {
        let basic = BASE64_STANDARD.encode(format!("{USER}:{secret}"));
        format!("CONNECT {host} HTTP/1.1\r\nHost: {host}\r\nProxy-Authorization: Basic {basic}\r\n\r\nhello")
    }

    #[test]
    fn a_line_to_a_silent_vendor_ends_with_the_session() {
        let vendor = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = vendor.local_addr().unwrap().port();
        let tunnel = Tunnel::open_to(&["localhost"], port, SECRET.into(), None).unwrap();
        let Door::Port(door) = tunnel.door() else {
            panic!("a port was asked for");
        };
        let mut line = TcpStream::connect((Ipv4Addr::LOCALHOST, *door)).unwrap();
        line.write_all(connect("localhost:443", SECRET).as_bytes()).unwrap();
        let (mut reached, _) = vendor.accept().unwrap();
        let shared = Arc::clone(&tunnel.shared);
        drop(tunnel);
        let mut heard = String::new();
        reached.set_read_timeout(Some(HEAD)).unwrap();
        reached.read_to_string(&mut heard).unwrap();
        line.set_read_timeout(Some(HEAD)).unwrap();
        line.read_to_string(&mut heard).unwrap();
        let until = Instant::now() + HEAD;
        while shared.connections.load(Ordering::SeqCst) > 0 {
            assert!(Instant::now() < until, "its place is free again");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn only_the_vendor_is_reached_and_only_with_the_secret() {
        let vendor = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = vendor.local_addr().unwrap().port();
        let answering = std::thread::spawn(move || {
            let (mut line, _) = vendor.accept().unwrap();
            let mut heard = String::new();
            line.read_to_string(&mut heard).unwrap();
            line.write_all(format!("{heard} back").as_bytes()).unwrap();
        });
        let tunnel = Tunnel::open_to(&["localhost"], port, SECRET.into(), None).unwrap();
        for refused in [
            connect("evil.example:443", SECRET),
            connect("localhost.evil.example:443", SECRET),
            connect("localhost:22", SECRET),
            connect("localhost:443", "guessed"),
            "GET /v1/models HTTP/1.1\r\nx-api-key: guessed\r\n\r\n".to_owned(),
            format!("POST /v1/messages HTTP/1.1\r\nx-api-key: {SECRET}\r\n\r\n"),
        ] {
            assert!(sent(&tunnel, &refused).starts_with("HTTP/1.1 403 "), "{refused}");
        }
        let answer = sent(&tunnel, &connect("LOCALHOST:443", SECRET));
        assert!(
            answer.starts_with("HTTP/1.1 200 ") && answer.ends_with("hello back"),
            "{answer}"
        );
        answering.join().unwrap();
        let look = format!("GET /v1/models HTTP/1.1\r\nx-api-key: {SECRET}\r\n\r\n");
        assert!(sent(&tunnel, &look).starts_with("HTTP/1.1 200 "));
    }
}
