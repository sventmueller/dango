use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::sockopt::{
    set_socket_keepalive, set_socket_send_buffer_size, set_tcp_keepcnt, set_tcp_keepidle, set_tcp_keepintvl,
};

/// How long the pump waits for a side that does nothing.
#[derive(Debug, Clone, Copy)]
struct Patience {
    /// How long the network may take none of what waits for it before the connection ends (E472).
    stalled: Duration,
    /// How long a conversation one side of which ended goes on without a byte in either direction.
    linger: Duration,
}

const PATIENCE: Patience = Patience {
    stalled: Duration::from_secs(30),
    linger: Duration::from_secs(30),
};

/// How much one turn moves at most in either direction.
const CHUNK: usize = 64 * 1024;

/// What the system holds of the bytes on their way out; a larger buffer hides from the sender how far a message is and
/// lets a sign of life wait behind it.
const SEND_BUFFER: usize = 128 * 1024;

/// How long the network may be silent before the system asks whether the peer is still there, how long it waits for an
/// answer before it asks again, and how often it asks before it ends the connection.
const KEEPALIVE: (Duration, Duration, u32) = (Duration::from_secs(60), Duration::from_secs(15), 4);

/// Has the system end `tcp` once the peer vanished, as nothing else tells where neither side sends, as in a terminal
/// nobody types in.
fn keep_alive(tcp: &TcpStream) -> rustix::io::Result<()> {
    let (idle, again, times) = KEEPALIVE;
    set_tcp_keepidle(tcp, idle)?;
    set_tcp_keepintvl(tcp, again)?;
    set_tcp_keepcnt(tcp, times)?;
    set_socket_keepalive(tcp, true)
}

/// Joins the TLS connection `tls` over `tcp` to `plain`, one end of a socket pair, on a thread of its own: what comes
/// in decrypted goes out at `plain`, what `plain` sends goes out encrypted. Neither direction waits for the other, and
/// one that ended leaves the other running; a network that takes nothing for half a minute ends both (E472).
pub fn pump(tls: rustls::Connection, tcp: TcpStream, plain: UnixStream) -> io::Result<()> {
    start(tls, tcp, plain, PATIENCE)
}

fn start(tls: rustls::Connection, tcp: TcpStream, plain: UnixStream, patience: Patience) -> io::Result<()> {
    tcp.set_nodelay(true)?;
    tcp.set_nonblocking(true)?;
    plain.set_nonblocking(true)?;
    // A system that refuses the size keeps its own.
    let _ = set_socket_send_buffer_size(&tcp, SEND_BUFFER);
    let _ = keep_alive(&tcp);
    std::thread::Builder::new()
        .name("wire-net-pump".into())
        .spawn(move || {
            let now = Instant::now();
            let mut joined = Joined {
                tls,
                tcp,
                plain,
                inward: Vec::new(),
                outward: Vec::new(),
                network_ended: false,
                local_ended: false,
                local_deaf: false,
                said_goodbye: false,
                written: now,
                moved: now,
                patience,
            };
            let _ = joined.run();
            joined.say_goodbye();
            let _ = joined.flush_network();
            let _ = joined.tcp.shutdown(Shutdown::Both);
            let _ = joined.plain.shutdown(Shutdown::Both);
        })?;
    Ok(())
}

struct Joined {
    tls: rustls::Connection,
    tcp: TcpStream,
    plain: UnixStream,
    /// Decrypted bytes `plain` has not taken yet.
    inward: Vec<u8>,
    /// Bytes of `plain` the TLS connection has not taken yet.
    outward: Vec<u8>,
    /// The peer sends nothing more.
    network_ended: bool,
    /// `plain` sends nothing more.
    local_ended: bool,
    /// Nobody reads at `plain` any more.
    local_deaf: bool,
    said_goodbye: bool,
    /// When the network last took something, or had nothing to take.
    written: Instant,
    /// When a byte last moved in either direction.
    moved: Instant,
    patience: Patience,
}

impl Joined {
    fn run(&mut self) -> io::Result<()> {
        let mut buffer = vec![0u8; CHUNK];
        loop {
            while self.deliver(&mut buffer)? {}
            self.send()?;
            if self.is_over() {
                return Ok(());
            }
            let (network, local) = self.wait()?;
            if network && self.reads_network() {
                self.read_network()?;
            }
            if local && self.reads_local() {
                self.read_local(&mut buffer)?;
            }
        }
    }

    /// Whether nothing is left to move: the local end's last went out, and the peer sends no more or nobody here reads.
    fn is_over(&self) -> bool {
        let received = self.local_deaf || (self.network_ended && self.inward.is_empty());
        self.said_goodbye && !self.tls.wants_write() && received
    }

    /// Hands what TLS decrypted to `plain`, as much as it takes; `true` while there may be more at once.
    fn deliver(&mut self, buffer: &mut [u8]) -> io::Result<bool> {
        if self.network_ended {
            return Ok(false);
        }
        if self.inward.is_empty() {
            match self.tls.reader().read(buffer) {
                Ok(0) => {
                    self.network_ended = true;
                    // The local end may be gone already, which its own end of the pair tells.
                    let _ = self.plain.shutdown(Shutdown::Write);
                    return Ok(false);
                }
                Ok(read) => self.inward.extend_from_slice(buffer.get(..read).unwrap_or_default()),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        if self.local_deaf {
            self.inward.clear();
            return Ok(true);
        }
        match self.plain.write(&self.inward) {
            Ok(written) => {
                self.inward.drain(..written);
                self.moved = Instant::now();
                Ok(true)
            }
            Err(error) if is_not_now(&error) => Ok(false),
            // What the local end sent before it stopped reading still goes out.
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                self.local_deaf = true;
                Ok(true)
            }
            Err(error) => Err(error),
        }
    }

    /// Encrypts what `plain` sent and writes what the network takes now.
    fn send(&mut self) -> io::Result<()> {
        loop {
            self.flush_network()?;
            if self.tls.wants_write() {
                return Ok(());
            }
            if self.outward.is_empty() {
                if !self.local_ended || self.said_goodbye {
                    return Ok(());
                }
                self.say_goodbye();
            } else {
                let taken = self.tls.writer().write(&self.outward)?;
                self.outward.drain(..taken);
            }
        }
    }

    fn say_goodbye(&mut self) {
        if !self.said_goodbye {
            self.said_goodbye = true;
            self.tls.send_close_notify();
        }
    }

    fn flush_network(&mut self) -> io::Result<()> {
        while self.tls.wants_write() {
            match self.tls.write_tls(&mut self.tcp) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(_) => {
                    self.written = Instant::now();
                    self.moved = self.written;
                }
                Err(error) if is_not_now(&error) => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        self.written = Instant::now();
        Ok(())
    }

    /// Whether the pump takes more from the network: not while the local end has not taken what came before.
    fn reads_network(&self) -> bool {
        !self.network_ended && self.inward.is_empty() && self.tls.wants_read()
    }

    /// Whether the pump takes more from the local end: not while the network has not taken what came before.
    fn reads_local(&self) -> bool {
        !self.local_ended && self.outward.is_empty() && !self.tls.wants_write()
    }

    fn read_network(&mut self) -> io::Result<()> {
        match self.tls.read_tls(&mut self.tcp) {
            // The end without a goodbye shows as an error of the reader, once it handed out what came before.
            Ok(_) => {
                self.moved = Instant::now();
                self.tls.process_new_packets().map_err(io::Error::other)?;
                Ok(())
            }
            Err(error) if is_not_now(&error) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn read_local(&mut self, buffer: &mut [u8]) -> io::Result<()> {
        match self.plain.read(buffer) {
            Ok(0) => self.local_ended = true,
            Ok(read) => {
                self.outward.extend_from_slice(buffer.get(..read).unwrap_or_default());
                self.moved = Instant::now();
            }
            Err(error) if is_not_now(&error) => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }

    /// How long the pump may wait for the sockets; an error once the network or a half-ended conversation stood still
    /// for too long, `None` while neither can.
    fn patience_left(&self, now: Instant) -> io::Result<Option<Duration>> {
        let stalled =
            (self.tls.wants_write()).then(|| (self.patience.stalled, now.saturating_duration_since(self.written)));
        let half = (self.network_ended || self.local_ended)
            .then(|| (self.patience.linger, now.saturating_duration_since(self.moved)));
        let mut left: Option<Duration> = None;
        for (patience, waited) in [stalled, half].into_iter().flatten() {
            match patience.checked_sub(waited) {
                Some(rest) if !rest.is_zero() => left = Some(left.map_or(rest, |left| left.min(rest))),
                _ => return Err(io::ErrorKind::TimedOut.into()),
            }
        }
        Ok(left)
    }

    /// Waits until a socket is ready for what the pump wants of it, or has ended; which of them, network first.
    fn wait(&self) -> io::Result<(bool, bool)> {
        loop {
            let left = self.patience_left(Instant::now())?;
            let timeout = left.and_then(|left| Timespec::try_from(left).ok());
            let wanted = |read: bool, write: bool| {
                let mut flags = PollFlags::empty();
                flags.set(PollFlags::IN, read);
                flags.set(PollFlags::OUT, write);
                flags
            };
            let network = wanted(self.reads_network(), self.tls.wants_write());
            let local = wanted(self.reads_local(), !self.inward.is_empty());
            // A socket nothing is wanted of stays out, as its end would wake the poll again and again.
            let mut fds = Vec::with_capacity(2);
            if !network.is_empty() {
                fds.push(PollFd::new(&self.tcp, network));
            }
            if !local.is_empty() {
                fds.push(PollFd::new(&self.plain, local));
            }
            match poll(&mut fds, timeout.as_ref()) {
                Ok(0) | Err(rustix::io::Errno::INTR) => {}
                Ok(_) => {
                    let mut ready = fds.iter().map(|fd| !fd.revents().is_empty());
                    let network = !network.is_empty() && ready.next().unwrap_or_default();
                    let local = !local.is_empty() && ready.next().unwrap_or_default();
                    return Ok((network, local));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

/// Whether the socket only cannot go on right now.
fn is_not_now(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
}

#[cfg(test)]
mod tests;
