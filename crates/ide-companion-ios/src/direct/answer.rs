//! How long the iPhone waits for a server's answer: as long as bytes arrive, whichever frame they belong to
//! (docs/phase-32.md, E469), though not for good.

use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

/// How long a call may take in all, so a server that sends events without end does not extend it for good.
const LONGEST: Duration = Duration::from_secs(10 * 60);

/// The wait for an answer on a stream whose read timeout says how long nothing may arrive, which a drop puts back.
pub(super) struct Awaited<'a> {
    stream: &'a UnixStream,
    patience: Duration,
    until: Instant,
}

impl Awaited<'_> {
    /// The wait for an answer on `stream`, from now on.
    pub(super) fn on(stream: &UnixStream) -> io::Result<Awaited<'_>> {
        Awaited::at_most(stream, LONGEST)
    }

    fn at_most(stream: &UnixStream, longest: Duration) -> io::Result<Awaited<'_>> {
        Ok(Awaited {
            stream,
            patience: stream.read_timeout()?.unwrap_or(super::ASK),
            until: Instant::now() + longest,
        })
    }

    /// Reads the next frame, of `most` bytes at most; an error once nothing arrived for too long.
    pub(super) fn frame(&self, most: usize) -> io::Result<Option<Vec<u8>>> {
        ide_wire_net::read_frame_up_to(&mut Paced(self), most)
    }
}

impl Drop for Awaited<'_> {
    fn drop(&mut self) {
        // macOS refuses an option on a socket whose peer closed, whose reads wait for nothing any more.
        let _ = self.stream.set_read_timeout(Some(self.patience));
    }
}

struct Paced<'a>(&'a Awaited<'a>);

impl Read for Paced<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut stream = self.0.stream;
        let left = self.0.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the server did not answer in time",
            ));
        }
        let _ = stream.set_read_timeout(Some(left.min(self.0.patience)));
        stream.read(buffer)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn frames_that_are_no_answer_do_not_extend_the_wait_for_good() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let patience = Duration::from_secs(5);
        ours.set_read_timeout(Some(patience)).unwrap();
        let chatter = std::thread::spawn(move || {
            let mut frame = Vec::new();
            ide_wire_net::write_frame(&mut frame, b"{}").unwrap();
            while theirs.write_all(&frame).is_ok() {}
        });
        let awaited = Awaited::at_most(&ours, Duration::from_millis(200)).unwrap();
        let ended = loop {
            match awaited.frame(100) {
                Ok(Some(body)) => assert_eq!(body, b"{}"),
                Ok(None) => panic!("the server hung up"),
                Err(error) => break error,
            }
        };
        assert_eq!(ended.kind(), io::ErrorKind::TimedOut);
        drop(awaited);
        assert_eq!(
            ours.read_timeout().unwrap(),
            Some(patience),
            "the next call waits as long"
        );
        drop(ours);
        chatter.join().unwrap();
    }

    #[test]
    fn an_answer_takes_as_long_as_its_bytes_arrive_and_fails_once_none_do() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let patience = Duration::from_millis(50);
        ours.set_read_timeout(Some(patience)).unwrap();
        let mut sent = Vec::new();
        ide_wire_net::write_frame(&mut sent, b"a long answer").unwrap();
        let silent = sent.split_off(sent.len() - 1);
        theirs.write_all(&sent).unwrap();
        let awaited = Awaited::on(&ours).unwrap();
        let started = Instant::now();
        let error = awaited.frame(100).unwrap_err();
        assert!(matches!(
            error.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ));
        assert!(started.elapsed() >= patience, "the silence counts from the last byte");
        theirs.write_all(&silent).unwrap();
        let mut last = [0; 1];
        Paced(&awaited).read_exact(&mut last).unwrap();
        assert_eq!(last, *b"r", "what arrives after a silence is read all the same");
    }

    #[test]
    fn an_answer_that_waits_in_the_socket_is_read_after_the_server_closed() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        ide_wire_net::write_frame(&mut theirs, b"last").unwrap();
        drop(theirs);
        let awaited = Awaited::on(&ours).unwrap();
        assert_eq!(awaited.frame(100).unwrap().as_deref(), Some(&b"last"[..]));
        assert_eq!(awaited.frame(100).unwrap(), None);
    }
}
