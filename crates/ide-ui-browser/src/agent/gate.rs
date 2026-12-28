//! The way out of the pages of an agent on another machine: a proxy on this Mac that looks names up itself and
//! connects to the very address it checked, so that no name leads a page to a server of this Mac. WebKit asks no proxy
//! about loopback addresses, which the shield's rules hold back instead. A server in the user's own network answers only
//! under a name the user allowed as a page, and no name changes between that network and the internet.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockRepairing;
use ide_core::diag::report;
use ide_core::thread::detach;

const DOING: &str = "leading an agent's pages past this Mac";
/// The most connections at once.
const MOST: usize = 256;
/// The most bytes a request to the proxy has.
const HEAD: usize = 8 * 1024;
/// How long the browser may take for its request, and a server to answer a connection.
const PATIENCE: Duration = Duration::from_secs(30);

/// Spares no port of a list a panic may have left half written.
const PORTS: (&str, fn(&mut Vec<u16>)) = ("the spared ports of an agent", Vec::clear);

/// Allows no host of what a panic may have left half written.
const HOSTS: (&str, fn(&mut Hosts)) = ("the hosts of an agent's pages", |hosts| hosts.allowed.clear());

#[derive(Debug, Default)]
struct Hosts {
    /// Those the user allowed as a page.
    allowed: BTreeSet<String>,
    /// Whether a host answered from the user's own network, as it did first.
    near: BTreeMap<String, bool>,
}

#[derive(Debug)]
struct Shared {
    /// What `Proxy-Authorization` holds in a request of the agent's own browser.
    pass: String,
    /// The ports of `127.0.0.1` that lead to the agent's machine.
    ports: Mutex<Vec<u16>>,
    hosts: Mutex<Hosts>,
    is_closed: AtomicBool,
    open: AtomicUsize,
}

/// The proxy of one agent, which takes no more connections once it is dropped.
#[derive(Debug)]
pub(super) struct Gate {
    at: SocketAddr,
    shared: Arc<Shared>,
}

impl Gate {
    /// A proxy for requests that carry `pass`.
    pub(super) fn open(pass: String) -> io::Result<Gate> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let at = listener.local_addr()?;
        let shared = Arc::new(Shared {
            pass,
            ports: Mutex::default(),
            hosts: Mutex::default(),
            is_closed: AtomicBool::new(false),
            open: AtomicUsize::new(0),
        });
        let theirs = Arc::clone(&shared);
        detach("agent-gate", move || listen(&listener, &theirs)).map_err(|unstarted| unstarted.error)?;
        Ok(Gate { at, shared })
    }

    pub(super) fn port(&self) -> u16 {
        self.at.port()
    }

    /// Lets the pages reach `ports` of `127.0.0.1` and no others.
    pub(super) fn spare(&self, ports: &[u16]) {
        *self.shared.ports.lock_repairing(PORTS.0, PORTS.1) = ports.to_vec();
    }

    /// The user allowed the site `origin` as a page, which may be a server in their own network.
    pub(super) fn admit(&self, origin: &str) {
        let authority = origin.split_once("://").map_or(origin, |(_, rest)| rest);
        let bare = authority
            .rsplit_once(':')
            .filter(|(_, port)| port.parse::<u16>().is_ok());
        let host = bare.map_or(authority, |(host, _)| host).trim_matches(['[', ']']);
        let mut hosts = self.shared.hosts.lock_repairing(HOSTS.0, HOSTS.1);
        hosts.allowed.insert(host.to_owned());
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.shared.is_closed.store(true, Ordering::Release);
        // The listener waits for a connection and looks only then whether it is closed.
        if let Err(why) = TcpStream::connect_timeout(&self.at, Duration::from_secs(1)) {
            report(DOING, why);
        }
    }
}

/// Counts a connection as long as it lasts.
struct Counted(Arc<Shared>);

impl Counted {
    fn new(shared: &Arc<Shared>) -> Option<Counted> {
        let counted = Counted(Arc::clone(shared));
        (shared.open.fetch_add(1, Ordering::AcqRel) < MOST).then_some(counted)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::AcqRel);
    }
}

fn listen(listener: &TcpListener, shared: &Arc<Shared>) {
    for browser in listener.incoming() {
        if shared.is_closed.load(Ordering::Acquire) {
            return;
        }
        let browser = match browser {
            Ok(browser) => browser,
            Err(why) if matches!(why.kind(), ErrorKind::ConnectionAborted | ErrorKind::Interrupted) => continue,
            Err(why) => return report(DOING, why),
        };
        let Some(counted) = Counted::new(shared) else { continue };
        let serves = move || {
            // A page or a server that hangs up is no news.
            drop(serve(browser, &counted.0));
        };
        if let Err(unstarted) = detach("agent-gate-way", serves) {
            report(DOING, unstarted.error);
        }
    }
}

fn serve(mut browser: TcpStream, shared: &Shared) -> io::Result<()> {
    browser.set_read_timeout(Some(PATIENCE))?;
    browser.set_write_timeout(Some(PATIENCE))?;
    let mut asked = Request::of(&head(&mut browser)?);
    // The browser shows its pass only once it was asked for it.
    if asked.pass.as_deref() != Some(shared.pass.as_str()) {
        browser.write_all(
            b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"agent\"\r\nContent-Length: 0\r\n\r\n",
        )?;
        asked = Request::of(&head(&mut browser)?);
    }
    if asked.pass.as_deref() != Some(shared.pass.as_str()) {
        return refuse(&mut browser, "403 Forbidden");
    }
    let Some((host, port)) = asked.to else {
        return refuse(&mut browser, "400 Bad Request");
    };
    let server = match reach(&host, port, shared) {
        Ok(server) => server,
        Err(why) if why.kind() == ErrorKind::PermissionDenied => return refuse(&mut browser, "403 Forbidden"),
        Err(_) => return refuse(&mut browser, "502 Bad Gateway"),
    };
    browser.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
    join(browser, server)
}

fn refuse(browser: &mut TcpStream, status: &str) -> io::Result<()> {
    write!(
        browser,
        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

/// The head of the next request, read byte by byte, as what follows it is for the server.
fn head(browser: &mut TcpStream) -> io::Result<String> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= HEAD {
            return Err(ErrorKind::InvalidData.into());
        }
        browser.read_exact(&mut byte)?;
        head.extend(byte);
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    to: Option<(String, u16)>,
    pass: Option<String>,
}

impl Request {
    fn of(head: &str) -> Request {
        let mut lines = head.lines();
        let mut words = lines.next().unwrap_or_default().split(' ');
        let to = (words.next() == Some("CONNECT"))
            .then(|| words.next())
            .flatten()
            .and_then(place);
        let pass = lines
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("Proxy-Authorization"))
            .map(|(_, value)| value.trim().to_owned());
        Request { to, pass }
    }
}

/// The host and port of `authority`, whose IPv6 address WebKit writes without brackets.
fn place(authority: &str) -> Option<(String, u16)> {
    let (host, port) = authority.rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty()).then_some((host.to_owned(), port.parse().ok()?))
}

/// A connection to `host`, to the first of its addresses that its pages may reach and that answers.
fn reach(host: &str, port: u16, shared: &Shared) -> io::Result<TcpStream> {
    let mut why = io::Error::from(ErrorKind::NotFound);
    #[cfg(feature = "selftest")]
    let host = super::selftest_probe::looked_up(host);
    for address in (host, port).to_socket_addrs()? {
        match connect(host, address, shared) {
            Ok(server) => return Ok(server),
            Err(error) => why = error,
        }
    }
    Err(why)
}

fn connect(host: &str, address: SocketAddr, shared: &Shared) -> io::Result<TcpStream> {
    let is_spared =
        address.ip() == Ipv4Addr::LOCALHOST && shared.ports.lock_repairing(PORTS.0, PORTS.1).contains(&address.port());
    if !is_spared && is_this_mac(address) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let is_near = !is_spared && is_near(address);
    if is_near && !shared.hosts.lock_repairing(HOSTS.0, HOSTS.1).allowed.contains(host) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let server = TcpStream::connect_timeout(&address, PATIENCE)?;
    // The Mac may have been given the address since.
    if !is_spared && server.local_addr()?.ip() == server.peer_addr()?.ip() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let mut hosts = shared.hosts.lock_repairing(HOSTS.0, HOSTS.1);
    if *hosts.near.entry(host.to_owned()).or_insert(is_near) != is_near {
        return Err(ErrorKind::PermissionDenied.into());
    }
    drop(hosts);
    Ok(server)
}

/// Whether `address` lies in a network of the user, such as at home, at work or in a VPN.
fn is_near(address: SocketAddr) -> bool {
    match address.ip().to_canonical() {
        IpAddr::V4(ip) => {
            let is_carriers = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
            ip.is_private() || ip.is_link_local() || ip.is_multicast() || ip.is_broadcast() || is_carriers
        }
        IpAddr::V6(ip) => {
            // Devices at home have public addresses too, which share the Mac's prefix.
            let beside = match from(address) {
                Some(IpAddr::V6(own)) => own.segments()[..4] == ip.segments()[..4],
                _ => false,
            };
            ip.is_unique_local() || ip.is_unicast_link_local() || ip.is_multicast() || beside
        }
    }
}

/// Whether `address` is one of this Mac, which reaches its own addresses from themselves.
fn is_this_mac(address: SocketAddr) -> bool {
    let ip = address.ip().to_canonical();
    ip.is_loopback() || ip.is_unspecified() || from(address) == Some(ip)
}

/// The address this Mac reaches `address` from. Connecting a datagram socket sends nothing.
fn from(address: SocketAddr) -> Option<IpAddr> {
    let ip = address.ip().to_canonical();
    let any = match ip {
        IpAddr::V4(_) => IpAddr::from(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let to = match (address, ip) {
        (SocketAddr::V6(_), IpAddr::V6(_)) => address,
        _ => SocketAddr::new(ip, address.port()),
    };
    let from = UdpSocket::bind((any, 0)).and_then(|socket| {
        socket.connect(to)?;
        socket.local_addr()
    });
    from.ok().map(|from| from.ip())
}

/// Passes on what either side sends until both are done.
fn join(browser: TcpStream, server: TcpStream) -> io::Result<()> {
    browser.set_read_timeout(None)?;
    browser.set_write_timeout(None)?;
    let (from, to) = (browser.try_clone()?, server.try_clone()?);
    detach("agent-gate-way", move || pass_on(&from, &to)).map_err(|unstarted| unstarted.error)?;
    pass_on(&server, &browser);
    Ok(())
}

fn pass_on(mut from: &TcpStream, mut to: &TcpStream) {
    let ended = match io::copy(&mut from, &mut to) {
        Ok(_) => to.shutdown(Shutdown::Write),
        // What broke on one side ends both.
        Err(_) => from.shutdown(Shutdown::Both).and(to.shutdown(Shutdown::Both)),
    };
    // A side that is gone already has nothing left to end.
    drop(ended);
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASS: &str = "Basic cGFzcw==";

    fn shared(ports: &[u16]) -> Shared {
        Shared {
            pass: PASS.into(),
            ports: Mutex::new(ports.to_vec()),
            hosts: Mutex::default(),
            is_closed: AtomicBool::new(false),
            open: AtomicUsize::new(0),
        }
    }

    /// The status the gate answers `CONNECT to` with, and the connection it is on.
    fn asked(gate: &Gate, to: &str, pass: &str) -> (String, TcpStream) {
        let mut stream = TcpStream::connect(gate.at).unwrap();
        write!(stream, "CONNECT {to} HTTP/1.1\r\nProxy-Authorization: {pass}\r\n\r\n").unwrap();
        let answer = head(&mut stream).unwrap();
        (answer.split(' ').nth(1).unwrap().to_owned(), stream)
    }

    #[test]
    fn a_request_names_its_place_and_its_pass() {
        let asked = Request::of("CONNECT shop.example:443 HTTP/1.1\r\nproxy-authorization: Basic eA==\r\n\r\n");
        assert_eq!(asked.to, Some(("shop.example".into(), 443)));
        assert_eq!(asked.pass.as_deref(), Some("Basic eA=="));
        assert_eq!(place("fe80::1:82"), Some(("fe80::1".into(), 82)));
        assert_eq!(place("[::1]:82"), Some(("::1".into(), 82)));
        assert_eq!(place("shop.example"), None);
        assert_eq!(Request::of("GET http://shop.example/ HTTP/1.1\r\n\r\n").to, None);
    }

    #[test]
    fn every_address_of_this_mac_is_known() {
        for own in [
            "127.0.0.1:1",
            "127.9.9.9:1",
            "0.0.0.0:1",
            "[::1]:1",
            "[::]:1",
            "[::ffff:127.0.0.1]:1",
        ] {
            assert!(is_this_mac(own.parse().unwrap()), "{own}");
        }
        assert!(!is_this_mac("192.0.2.1:1".parse().unwrap()));
        let out = UdpSocket::bind("0.0.0.0:0").unwrap();
        // Without a network the Mac has no other address.
        if out.connect("192.0.2.1:9").is_ok() {
            let own = out.local_addr().unwrap();
            assert!(is_this_mac(own), "{own}");
        }
    }

    #[test]
    fn only_a_spared_port_of_this_mac_is_reached() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let refused = reach("localhost", port, &shared(&[])).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::PermissionDenied);
        assert!(reach("127.0.0.1", port, &shared(&[port])).is_ok());
    }

    #[test]
    fn the_users_network_is_told_from_the_internet() {
        for near in [
            "192.168.178.1:80",
            "10.0.0.1:80",
            "169.254.1.1:80",
            "100.100.1.1:80",
            "[fd00::1]:80",
            "[fe80::1]:80",
        ] {
            assert!(is_near(near.parse().unwrap()), "{near}");
        }
        for far in ["1.1.1.1:80", "100.128.0.1:80", "[2001:db8::1]:80"] {
            assert!(!is_near(far.parse().unwrap()), "{far}");
        }
    }

    #[test]
    fn a_server_nearby_needs_the_users_word_and_no_name_changes_its_side() {
        let gate = Gate::open(PASS.into()).unwrap();
        let near = "192.168.178.1:80".parse().unwrap();
        let refused = connect("router.example", near, &gate.shared).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::PermissionDenied);
        gate.admit("http://router.example:8080");
        gate.admit("http://[fd00::1]");
        let mut hosts = gate.shared.hosts.lock().unwrap();
        assert!(hosts.allowed.iter().eq(["fd00::1", "router.example"]));
        hosts.near.insert("localhost".into(), true);
        drop(hosts);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        gate.spare(&[port]);
        let moved = reach("localhost", port, &gate.shared).unwrap_err();
        assert_eq!(moved.kind(), ErrorKind::PermissionDenied);
    }

    #[test]
    fn the_gate_asks_for_its_pass_and_passes_on_what_is_sent() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let gate = Gate::open(PASS.into()).unwrap();
        let to = format!("127.0.0.1:{port}");
        assert_eq!(asked(&gate, &to, "Basic eA==").0, "407");
        assert_eq!(asked(&gate, &to, PASS).0, "403");

        gate.spare(&[port]);
        let (status, mut stream) = asked(&gate, &to, PASS);
        assert_eq!(status, "200");
        let mut server = listener.accept().unwrap().0;
        stream.write_all(b"ping").unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut heard = String::new();
        server.read_to_string(&mut heard).unwrap();
        assert_eq!(heard, "ping");
        server.write_all(b"pong").unwrap();
        drop(server);
        heard.clear();
        stream.read_to_string(&mut heard).unwrap();
        assert_eq!(heard, "pong");
    }
}
