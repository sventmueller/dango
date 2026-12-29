//! Single requests to services whose addresses others name, such as in a redirect or a sign-in's metadata: none of
//! them may lead into the user's own network, so the name is judged by what it resolves to as the connection is made.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::hop::{Reply, Request};
use crate::net::{Download, Net, named, single_reply, tls};

/// Which machines a client reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaches {
    /// Those of the public internet, over HTTPS alone.
    Public,
    /// Also those of the user's own network and plain HTTP, for an address the user typed.
    Anywhere,
}

/// A client whose every request is a single one: a redirect comes back as an answer.
pub struct Outward {
    agent: ureq::Agent,
}

impl Outward {
    /// A client whose requests are for `purpose`, which waits at most `read` for bytes.
    pub fn new(purpose: &str, reaches: Reaches, read: Duration) -> Outward {
        let config = ureq::Agent::config_builder()
            .tls_config(tls())
            .https_only(reaches == Reaches::Public)
            .http_status_as_error(false)
            .max_redirects(0)
            // A proxy would look the name up itself, past the check.
            .proxy(None)
            .user_agent(named(purpose))
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_per_read(Some(read))
            .build();
        let resolver = Judged {
            inner: DefaultResolver::default(),
            reaches,
        };
        Outward {
            agent: ureq::Agent::with_parts(config, DefaultConnector::default(), resolver),
        }
    }

    /// Ends every request of this client at once, also one waiting for an answer; it takes no further ones.
    pub fn close(&self) {
        self.agent.clone().shutdown();
    }
}

impl Net for Outward {
    fn get(&self, url: &str, _accept: &str) -> io::Result<Download> {
        let why = format!("{url}: this client sends single requests only");
        Err(io::Error::new(io::ErrorKind::Unsupported, why))
    }

    fn once(&self, request: &Request) -> io::Result<Reply> {
        single_reply(&self.agent, request)
    }
}

/// Whether a request that ended in `error` surely never reached the service, so that it may be sent again.
pub fn never_sent(error: &io::Error) -> bool {
    let ureq = (error.get_ref()).and_then(|inner| inner.downcast_ref::<ureq::Error>());
    match ureq {
        Some(
            ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
            | ureq::Error::RequireHttpsOnly(_)
            | ureq::Error::BadUri(_)
            | ureq::Error::Tls(_)
            | ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect),
        ) => true,
        Some(ureq::Error::Io(inner)) => matches!(
            inner.kind(),
            io::ErrorKind::ConnectionRefused | io::ErrorKind::PermissionDenied
        ),
        _ => false,
    }
}

#[derive(Debug)]
struct Judged {
    inner: DefaultResolver,
    reaches: Reaches,
}

impl std::fmt::Debug for Outward {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Outward").finish_non_exhaustive()
    }
}

impl Resolver for Judged {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.inner.resolve(uri, config, timeout)?;
        if self.reaches == Reaches::Public && found.iter().any(|address| !is_public(address.ip())) {
            let why = format!("{} is in the own network", uri.host().unwrap_or_default());
            return Err(ureq::Error::Io(io::Error::new(io::ErrorKind::PermissionDenied, why)));
        }
        Ok(found)
    }
}

/// Whether `ip` is an address of the public internet.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [first, second, third, _] = ip.octets();
    let shared = first == 100 && (64..128).contains(&second);
    let protocols = (first, second, third) == (192, 0, 0);
    let benchmarks = first == 198 && (18..20).contains(&second);
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_documentation()
        || shared
        || protocols
        || benchmarks
        || first == 0
        || first >= 224)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [first, second, ..] = ip.segments();
    if let Some(inner) = ip.to_ipv4_mapped() {
        return is_public_v4(inner);
    }
    // Only 2000::/3 is handed out; within it, 6to4 and Teredo carry an IPv4 address that could be any.
    let global = (0x2000..0x4000).contains(&first);
    let tunnel = first == 0x2002 || (first == 0x2001 && second == 0);
    let documentation = first == 0x2001 && second == 0x0db8;
    global && !tunnel && !documentation
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_network_is_told_from_the_internet() {
        for own in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.100.1.1",
            "0.0.0.0",
            "224.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
        ] {
            assert!(!is_public(own.parse().unwrap()), "{own}");
        }
        for public in ["1.1.1.1", "140.82.121.4", "2606:4700::1111", "::ffff:1.1.1.1"] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
    }

    #[test]
    fn a_name_that_leads_into_the_own_network_is_refused_before_anything_is_sent() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("https://localhost:{port}/");
        let request = Request {
            method: "GET",
            url: &url,
            headers: &[],
            body: &[],
        };
        let refused = Outward::new("test", Reaches::Public, Duration::from_secs(5))
            .once(&request)
            .err()
            .unwrap();
        assert!(refused.to_string().contains("own network"), "{refused}");
        assert!(never_sent(&refused));
        assert!(listener.accept().is_err(), "nothing connected");
    }
}
