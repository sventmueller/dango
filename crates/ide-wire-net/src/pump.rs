use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;

use rustix::event::{PollFd, PollFlags, poll};

/// Joins the TLS connection `tls` over `tcp` to `plain`, one end of a socket pair, on a thread of its own: what comes
/// in decrypted goes out at `plain`, what `plain` sends goes out encrypted, until either side ends.
pub fn pump(tls: rustls::Connection, tcp: TcpStream, plain: UnixStream) -> io::Result<()> {
    tcp.set_read_timeout(None)?;
    tcp.set_write_timeout(None)?;
    tcp.set_nodelay(true)?;
    std::thread::Builder::new()
        .name("wire-net-pump".into())
        .spawn(move || {
            let mut joined = Joined { tls, tcp, plain };
            let _ = joined.run();
            joined.tls.send_close_notify();
            let _ = joined.flush_tls();
            let _ = joined.tcp.shutdown(std::net::Shutdown::Both);
            let _ = joined.plain.shutdown(std::net::Shutdown::Both);
        })?;
    Ok(())
}

struct Joined {
    tls: rustls::Connection,
    tcp: TcpStream,
    plain: UnixStream,
}

/// How much one turn moves at most in either direction.
const CHUNK: usize = 64 * 1024;

impl Joined {
    fn run(&mut self) -> io::Result<()> {
        let mut buffer = vec![0u8; CHUNK];
        loop {
            if !self.deliver(&mut buffer)? {
                return Ok(());
            }
            self.flush_tls()?;
            let (network, local) = self.wait()?;
            if network {
                if self.tls.read_tls(&mut self.tcp)? == 0 {
                    return Ok(());
                }
                self.tls.process_new_packets().map_err(io::Error::other)?;
            }
            if local {
                let read = self.plain.read(&mut buffer)?;
                let Some(bytes) = buffer.get(..read).filter(|bytes| !bytes.is_empty()) else {
                    return Ok(());
                };
                self.tls.writer().write_all(bytes)?;
            }
        }
    }

    /// Hands what TLS decrypted to `plain`; `false` once the peer closed the session.
    fn deliver(&mut self, buffer: &mut [u8]) -> io::Result<bool> {
        loop {
            match self.tls.reader().read(buffer) {
                Ok(0) => return Ok(false),
                Ok(read) => self.plain.write_all(buffer.get(..read).unwrap_or_default())?,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                Err(error) => return Err(error),
            }
        }
    }

    fn flush_tls(&mut self) -> io::Result<()> {
        while self.tls.wants_write() {
            self.tls.write_tls(&mut self.tcp)?;
        }
        Ok(())
    }

    /// Waits until either socket has something, or ended; which of them, network first.
    fn wait(&self) -> io::Result<(bool, bool)> {
        let wanted = PollFlags::IN;
        let mut fds = [PollFd::new(&self.tcp, wanted), PollFd::new(&self.plain, wanted)];
        loop {
            match poll(&mut fds, None) {
                Ok(_) => break,
                Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let ready = |fd: &PollFd<'_>| !fd.revents().is_empty();
        let [network, local] = &fds;
        Ok((ready(network), ready(local)))
    }
}
