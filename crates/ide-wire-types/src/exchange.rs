//! Calls over a stream one after the other, each waiting for its answer before anything else happens: how the iPhone
//! talks to a server, and how a connection starts that carries something else after its first answer. A client with
//! calls side by side has `ide-server-client`.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use ide_base::framing;
use serde::Deserialize;
use serde_json::Value;

use crate::{Call, Content, Incoming, Limits, Message, Refusal, Reply, refusal};

/// How long a call may take in all, so a server that sends events without end does not extend it for good.
const LONGEST: Duration = Duration::from_secs(10 * 60);

/// One side of a connection that sends a call and waits for its answer, while something arrives at least as often as the
/// stream's read timeout says (docs/phase-32.md, E469); what else comes in between is passed over.
pub struct Exchange {
    stream: UnixStream,
    next: i64,
    /// What the other side takes at most; nothing larger goes out.
    pub limits: Limits,
    largest: usize,
}

impl Exchange {
    /// Calls over `stream`, from which no frame of more than `largest` bytes is taken.
    pub fn over(stream: UnixStream, largest: usize) -> Exchange {
        Exchange {
            stream,
            next: 0,
            limits: Limits::default(),
            largest,
        }
    }

    /// The stream, whose read timeout is how long nothing may arrive.
    pub fn stream(&self) -> &UnixStream {
        &self.stream
    }

    /// The stream after the calls, with everything that came after the last answer still in it.
    pub fn into_stream(self) -> UnixStream {
        self.stream
    }

    /// Sends `call` and waits for its reply; [`Refusal::of_error`] tells an error that is the other side's refusal.
    pub fn ask(&mut self, call: Call) -> io::Result<Reply> {
        let expected = call.expects();
        let result = self.result(call)?;
        expected.read(&result).map_err(invalid)
    }

    /// [`Exchange::ask`] with the result as it came, for a caller that needs less of it than its reply holds.
    pub fn result(&mut self, call: Call) -> io::Result<Content> {
        self.next += 1;
        let id = self.next;
        let body = Message::Call { id, call }.to_body()?;
        if (self.limits.message_bytes).is_some_and(|most| u64::try_from(body.len()).is_ok_and(|length| length > most)) {
            return Err(Refusal::coded(refusal::TOO_LARGE, "the message is larger than the server takes").into());
        }
        self.stream.write_all(&framing::frame(&body))?;
        self.stream.flush()?;
        let awaited = Awaited::on(&self.stream)?;
        loop {
            let body = (awaited.frame(self.largest)?)
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the server hung up"))?;
            match Incoming::read(&body) {
                Incoming::Reply { id: of, reply } if of == id => return reply.0.map_err(io::Error::from),
                // A refusal without an id is one of a frame the server could not read, and only one is under way.
                Incoming::Refused(why) => return Err(why.into()),
                Incoming::Invalid(why) if why.is(refusal::NO_JSON) || answers(&body, id) => return Err(invalid(why)),
                _ => {}
            }
        }
    }
}

/// Whether `body`, which holds no message of the protocol, has the id of the call under way.
fn answers(body: &[u8], id: i64) -> bool {
    #[derive(Deserialize)]
    struct Named {
        id: Value,
    }
    serde_json::from_slice::<Named>(body).is_ok_and(|named| named.id == id)
}

fn invalid(why: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// The wait for an answer on a stream, whose read timeout says how long nothing may arrive and is put back at the end.
struct Awaited<'a> {
    stream: &'a UnixStream,
    patience: Option<Duration>,
    until: Instant,
}

impl Awaited<'_> {
    fn on(stream: &UnixStream) -> io::Result<Awaited<'_>> {
        Awaited::at_most(stream, LONGEST)
    }

    fn at_most(stream: &UnixStream, longest: Duration) -> io::Result<Awaited<'_>> {
        Ok(Awaited {
            stream,
            patience: stream.read_timeout()?,
            until: Instant::now() + longest,
        })
    }

    /// Reads the next frame, of `most` bytes at most; an error once nothing arrived for too long.
    fn frame(&self, most: usize) -> io::Result<Option<Vec<u8>>> {
        framing::read_unbuffered(&mut Paced(self), most)
    }
}

impl Drop for Awaited<'_> {
    fn drop(&mut self) {
        // macOS refuses an option on a socket whose peer closed, whose reads wait for nothing any more.
        let _ = self.stream.set_read_timeout(self.patience);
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
        let patience = self.0.patience.map_or(left, |patience| left.min(patience));
        let _ = stream.set_read_timeout(Some(patience));
        stream.read(buffer)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::refusal::{self, FAILED};

    /// What `call` came to where the server answers it with `answers`, in which `null` stands for the call's id.
    fn asked(call: Call, answers: &[Value]) -> io::Result<Content> {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        for answer in answers {
            theirs
                .write_all(&framing::frame(answer.to_string().as_bytes()))
                .unwrap();
        }
        let mut exchange = Exchange::over(ours, 1024);
        exchange.result(call)
    }

    #[test]
    fn what_is_no_answer_to_the_call_is_passed_over() {
        let answers = [
            json!({"jsonrpc": "2.0", "method": "holograms/shown", "params": {}}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "holograms/ask", "params": {}}),
            json!({"jsonrpc": "2.0", "id": 7, "result": {"instance": "earlier"}}),
            json!({"jsonrpc": "2.0", "id": "text", "result": {"instance": "of another side"}}),
            json!({"jsonrpc": "2.0"}),
            json!({"jsonrpc": "2.0", "id": 1, "result": {"instance": "i"}}),
        ];
        assert_eq!(asked(Call::Ping, &answers).unwrap().text(), r#"{"instance":"i"}"#);
    }

    #[test]
    fn a_refusal_with_or_without_the_calls_id_is_the_calls() {
        for id in [json!(1), Value::Null] {
            let refused = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "no"}});
            let error = asked(Call::Status, &[refused]).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
            assert!(Refusal::of_error(&error).is_some_and(|why| why.is(FAILED)));
        }
    }

    #[test]
    fn an_answer_that_cannot_be_read_ends_the_wait() {
        for broken in [
            json!({"jsonrpc": "2.0", "id": 1}),
            json!({"jsonrpc": "3.0", "id": 1, "result": {}}),
        ] {
            let error = asked(Call::Ping, &[broken]).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
        assert_eq!(
            asked(Call::Ping, &[json!({"jsonrpc": "2.0", "id": 1, "result": null})])
                .unwrap()
                .text(),
            "null"
        );
    }

    #[test]
    fn a_call_larger_than_the_server_takes_does_not_go_out() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut exchange = Exchange::over(ours, 1024);
        exchange.limits.message_bytes = Some(10);
        let error = exchange.result(Call::Status).unwrap_err();
        assert!(Refusal::of_error(&error).is_some_and(|why| why.is(refusal::TOO_LARGE)));
        theirs.set_nonblocking(true).unwrap();
        let read = (&theirs).read(&mut [0; 1]);
        assert_eq!(read.unwrap_err().kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn frames_that_are_no_answer_do_not_extend_the_wait_for_good() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let patience = Duration::from_secs(5);
        ours.set_read_timeout(Some(patience)).unwrap();
        let chatter = std::thread::spawn(move || {
            let frame = framing::frame(b"{}");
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
        let mut sent = framing::frame(b"a long answer");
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
        theirs.write_all(&framing::frame(b"last")).unwrap();
        drop(theirs);
        let awaited = Awaited::on(&ours).unwrap();
        assert_eq!(awaited.frame(100).unwrap().as_deref(), Some(&b"last"[..]));
        assert_eq!(awaited.frame(100).unwrap(), None);
    }
}
