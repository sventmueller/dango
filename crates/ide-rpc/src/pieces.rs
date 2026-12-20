//! Large messages in pieces (docs/phase-32.md, Y1): once both sides can, a message above [`SIZE`] leaves as several
//! frames, between which the queue lets what is urgent pass, and the [`Joiner`] of the other side puts it together
//! again. A piece names its message and the message's whole length; a length of zero takes a begun message back.

use std::io::{self, BufRead};

use ide_process::framing;

/// The largest piece a message leaves in.
pub(crate) const SIZE: usize = 256 * 1024;

/// What one side joins at most.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The bytes all begun messages together may say they have.
    pub total: usize,
    /// The messages that may be begun at once; the [`Queue`](crate::queue::Queue) begins at most two, an ordinary one
    /// and an urgent one.
    pub open: usize,
}

impl Limits {
    /// What a [`Transport`](crate::Transport) joins and sends.
    pub const STANDARD: Limits = Limits {
        total: 1 << 30,
        open: 4,
    };
}

/// A frame that carries `body`, a part of message `message`, whose whole body has `total` bytes.
pub(crate) fn piece(message: u64, total: usize, body: &[u8]) -> Vec<u8> {
    framing::part(&format!("{message} {total}"), body)
}

/// What a [`Joiner`] read.
#[derive(Debug, PartialEq, Eq)]
pub enum Joined {
    /// A whole message.
    Message(Vec<u8>),
    /// A part of one that is not whole yet, or that was taken back.
    Part,
    /// The stream ended between frames.
    End,
}

/// A message some pieces of which came.
struct Begun {
    message: u64,
    total: usize,
    body: Vec<u8>,
}

/// Puts the messages of one stream together; a piece that does not fit is an error, after which the stream says nothing
/// that can be trusted.
pub struct Joiner {
    limits: Limits,
    begun: Vec<Begun>,
}

impl Joiner {
    /// A joiner that takes no more than `limits`.
    pub fn new(limits: Limits) -> Joiner {
        Joiner {
            limits,
            begun: Vec::new(),
        }
    }

    /// Reads the next frame of `reader`.
    pub fn read(&mut self, reader: &mut impl BufRead) -> io::Result<Joined> {
        let Some(head) = framing::read_head(reader)? else {
            return Ok(Joined::End);
        };
        let Some(part) = &head.part else {
            let mut body = Vec::new();
            framing::read_body(reader, head.length, &mut body)?;
            return Ok(Joined::Message(body));
        };
        let (message, total) = parse(part).ok_or_else(|| invalid("a piece that names no message"))?;
        let at = self.begun.iter().position(|begun| begun.message == message);
        if total == 0 {
            let at = at.filter(|_| head.length == 0);
            self.begun
                .swap_remove(at.ok_or_else(|| invalid("a message taken back that was not begun"))?);
            return Ok(Joined::Part);
        }
        let at = match at {
            Some(at) => at,
            None => self.begin(message, total)?,
        };
        let Some(begun) = self.begun.get_mut(at) else {
            return Err(invalid("a piece of no message"));
        };
        if begun.total != total || head.length == 0 || head.length > total - begun.body.len() {
            return Err(invalid("a piece that does not fit its message"));
        }
        framing::read_body(reader, head.length, &mut begun.body)?;
        if begun.body.len() < total {
            return Ok(Joined::Part);
        }
        Ok(Joined::Message(self.begun.swap_remove(at).body))
    }

    /// Makes room for message `message` of `total` bytes, whose memory grows with what comes of it; gives its place.
    fn begin(&mut self, message: u64, total: usize) -> io::Result<usize> {
        let said: usize = self.begun.iter().map(|begun| begun.total).sum();
        if self.begun.len() >= self.limits.open || total > self.limits.total.saturating_sub(said) {
            return Err(invalid("more messages in pieces than fit"));
        }
        self.begun.push(Begun {
            message,
            total,
            body: Vec::new(),
        });
        Ok(self.begun.len() - 1)
    }

    /// How many messages are begun, and the bytes of them that came.
    pub fn load(&self) -> (usize, usize) {
        (self.begun.len(), self.begun.iter().map(|begun| begun.body.len()).sum())
    }
}

fn parse(part: &str) -> Option<(u64, usize)> {
    let (message, total) = part.split_once(' ')?;
    Some((message.parse().ok()?, total.parse().ok()?))
}

fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.to_owned())
}

#[cfg(test)]
mod tests;
