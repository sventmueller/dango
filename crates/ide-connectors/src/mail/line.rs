//! Encrypted connections to servers that speak no HTTP, such as those for mail. Signing in takes a [`Line`] over [`Secured`], so that no password can leave
//! on one that is not encrypted yet.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use ide_net::{Reaches, is_public};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use rustls_platform_verifier::BuilderVerifierExt;

use crate::mcp::Failure;

/// How long finding and reaching a server may take.
const REACH: Duration = Duration::from_secs(20);
/// How long one connection may last, however steadily a server sends.
const WHOLE: Duration = Duration::from_secs(300);

/// How such servers are reached and what their certificates are checked against.
pub(crate) struct Dial {
    config: Arc<ClientConfig>,
    silence: Duration,
}

impl Dial {
    /// Certificates are checked against the system's store; a server may stay silent for `silence`.
    pub(crate) fn new(silence: Duration) -> Result<Dial, Failure> {
        let config = ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .and_then(BuilderVerifierExt::with_platform_verifier)
            .map_err(|error| Failure::NotSent(error.to_string()))?
            .with_no_client_auth();
        Ok(Dial::with(Arc::new(config), silence))
    }

    pub(crate) fn with(config: Arc<ClientConfig>, silence: Duration) -> Dial {
        Dial { config, silence }
    }

    /// A connection to `host` that is not encrypted yet; into the user's own network only as `reaches` says.
    pub(crate) fn open(&self, host: &str, port: u16, reaches: Reaches) -> Result<Line<Timed>, Failure> {
        let until = Instant::now() + REACH;
        let unreached = |why: String| Failure::NotSent(format!("{host}: {why}"));
        let found = resolve(host, port).map_err(|error| unreached(error.to_string()))?;
        if reaches == Reaches::Public && found.iter().any(|address| !is_public(address.ip())) {
            return Err(unreached("it is in the own network".into()));
        }
        let mut last = "no address was found".to_owned();
        for address in found {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match TcpStream::connect_timeout(&address, left) {
                Ok(socket) => {
                    return Ok(Line::over(Timed {
                        socket,
                        silence: self.silence,
                        until: Instant::now() + WHOLE,
                    }));
                }
                Err(error) => last = error.to_string(),
            }
        }
        Err(unreached(last))
    }
}

#[expect(
    deprecated,
    reason = "aws-lc-rs, the post-quantum provider, needs a C toolchain the Linux builds avoid; ureq uses ring too"
)]
pub(super) fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// The addresses of `host`, asked for on a thread of its own, as the system's lookup knows no time limit.
fn resolve(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    let (tell, told) = mpsc::channel();
    let host = host.to_owned();
    std::thread::Builder::new().name("mail-lookup".into()).spawn(move || {
        let found = (host.as_str(), port).to_socket_addrs().map(Iterator::collect);
        // Whoever asked may have given up by now.
        tell.send(found).ok();
    })?;
    told.recv_timeout(REACH)
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
}

/// A socket that ends with its deadline.
pub(crate) struct Timed {
    socket: TcpStream,
    silence: Duration,
    until: Instant,
}

impl Timed {
    fn left(&self) -> io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(left.min(self.silence))
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.left()?))?;
        self.socket.read(buffer)
    }
}

impl Write for Timed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.left()?))?;
        self.socket.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

/// An encrypted connection to a server whose certificate was checked.
pub(crate) type Secured = StreamOwned<ClientConnection, Timed>;

/// A connection read line by line, never more than the caller allows.
pub(crate) struct Line<S: Read + Write> {
    stream: BufReader<S>,
}

impl<S: Read + Write> Line<S> {
    fn over(stream: S) -> Line<S> {
        Line {
            stream: BufReader::new(stream),
        }
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let stream = self.stream.get_mut();
        stream.write_all(bytes)?;
        stream.flush()
    }

    /// Adds the next line to `into`, its end included; an error for one longer than `most` bytes.
    pub(super) fn line(&mut self, into: &mut Vec<u8>, most: usize) -> io::Result<()> {
        let limit = u64::try_from(most).unwrap_or(u64::MAX);
        let read = (&mut self.stream).take(limit).read_until(b'\n', into)?;
        if read > 0 && into.ends_with(b"\n") {
            Ok(())
        } else if read >= most {
            Err(too_long())
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }

    /// Adds the next `count` bytes to `into`.
    pub(crate) fn exactly(&mut self, into: &mut Vec<u8>, count: usize) -> io::Result<()> {
        let limit = u64::try_from(count).unwrap_or(u64::MAX);
        let read = (&mut self.stream).take(limit).read_to_end(into)?;
        if read == count {
            Ok(())
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }
}

pub(super) fn too_long() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the mail server sent more than is read")
}

impl Line<Timed> {
    /// The same connection encrypted, once the certificate of `host` was checked.
    pub(crate) fn secure(self, dial: &Dial, host: &str) -> Result<Line<Secured>, Failure> {
        // What came before the encryption anyone on the way could have written (CVE-2011-0411).
        if !self.stream.buffer().is_empty() {
            return Err(Failure::NotSent(format!("{host} spoke before the encryption began")));
        }
        let failed = |why: String| Failure::NotSent(format!("no encrypted connection to {host}: {why}"));
        let name = ServerName::try_from(host.to_owned()).map_err(|error| failed(error.to_string()))?;
        let mut tls =
            ClientConnection::new(Arc::clone(&dial.config), name).map_err(|error| failed(error.to_string()))?;
        let mut socket = self.stream.into_inner();
        while tls.is_handshaking() {
            tls.complete_io(&mut socket)
                .map_err(|error| failed(error.to_string()))?;
        }
        Ok(Line::over(StreamOwned::new(tls, socket)))
    }
}
