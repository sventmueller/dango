//! A stream with one deadline for everything read and written (docs/phase-32.md, E467): a timeout per read would let a
//! peer that sends a byte at a time stay forever.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// A stream whose next read or write can be limited.
pub(crate) trait Limited {
    fn limit(&self, left: Duration) -> io::Result<()>;
}

impl Limited for TcpStream {
    fn limit(&self, left: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(left))?;
        self.set_write_timeout(Some(left))
    }
}

pub(crate) struct Timed<S> {
    stream: S,
    until: Instant,
    now: Box<dyn Fn() -> Instant + Send>,
}

impl<S: Limited> Timed<S> {
    pub(crate) fn new(stream: S, until: Instant) -> Timed<S> {
        Timed::by(stream, until, Instant::now)
    }

    /// [`Timed::new`] on the clock `now`.
    pub(crate) fn by(stream: S, until: Instant, now: impl Fn() -> Instant + Send + 'static) -> Timed<S> {
        Timed {
            stream,
            until,
            now: Box::new(now),
        }
    }

    pub(crate) fn get(&self) -> &S {
        &self.stream
    }

    pub(crate) fn into_inner(self) -> S {
        self.stream
    }

    fn limited(&mut self) -> io::Result<&mut S> {
        let left = self.until.saturating_duration_since((self.now)());
        if left.is_zero() {
            return Err(late());
        }
        self.stream.limit(left)?;
        Ok(&mut self.stream)
    }
}

fn late() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "the opening took too long")
}

/// A socket reports its timeout as `WouldBlock`, which rustls takes for "nothing yet" and goes on.
fn timed(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::WouldBlock {
        late()
    } else {
        error
    }
}

impl<S: Limited + Read> Read for Timed<S> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.limited()?.read(buffer).map_err(timed)
    }
}

impl<S: Limited + Write> Write for Timed<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.limited()?.write(bytes).map_err(timed)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    /// A peer that sends one byte of its frame with every read, each taking a second of the clock.
    struct Slow {
        bytes: std::vec::IntoIter<u8>,
        clock: Arc<AtomicU64>,
    }

    impl Limited for Slow {
        fn limit(&self, left: Duration) -> io::Result<()> {
            assert!(!left.is_zero());
            Ok(())
        }
    }

    impl Read for Slow {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.clock.fetch_add(1, Ordering::Relaxed);
            Ok(self
                .bytes
                .by_ref()
                .take(1)
                .zip(buffer)
                .map(|(byte, to)| *to = byte)
                .count())
        }
    }

    /// How reading the frame ends with `seconds` for all of it, and how many reads it took.
    fn read_within(seconds: u64) -> (io::Result<Option<Vec<u8>>>, u64) {
        let mut frame = Vec::new();
        crate::write_frame(&mut frame, b"hello").unwrap();
        let clock = Arc::new(AtomicU64::new(0));
        let slow = Slow {
            bytes: frame.into_iter(),
            clock: Arc::clone(&clock),
        };
        let start = Instant::now();
        let read = Arc::clone(&clock);
        let now = move || start + Duration::from_secs(read.load(Ordering::Relaxed));
        let mut timed = Timed::by(slow, start + Duration::from_secs(seconds), now);
        let result = crate::read_frame(&mut timed);
        (result, clock.load(Ordering::Relaxed))
    }

    #[test]
    fn a_peer_that_sends_a_byte_at_a_time_runs_into_the_one_deadline() {
        let (late, reads) = read_within(10);
        assert_eq!(late.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(reads, 10);
        assert_eq!(read_within(1000).0.unwrap().unwrap(), b"hello");
    }

    #[test]
    fn a_deadline_that_passed_reads_and_writes_nothing() {
        let (ours, _theirs) = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let ours = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            (ours, listener.accept().unwrap())
        };
        let mut timed = Timed::new(ours, Instant::now());
        assert_eq!(timed.read(&mut [0]).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(timed.write(&[0]).unwrap_err().kind(), io::ErrorKind::TimedOut);
    }
}
