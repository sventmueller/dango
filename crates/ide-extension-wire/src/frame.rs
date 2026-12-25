//! A message on the socket: two lengths, the JSON of its head, and the bytes that travel beside it.

use std::fmt;
use std::io::{self, Read, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::limits;

/// One message: its head and what is too large or too plain for JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame<T> {
    pub head: T,
    pub body: Vec<u8>,
}

/// Why a connection cannot go on.
#[derive(Debug)]
pub enum WireError {
    /// The socket failed or ended inside a message.
    Io(io::Error),
    /// A message is longer than it may be; nothing of it was read or sent.
    TooLong { length: u64, limit: u64 },
    /// The JSON is not one of the messages.
    Unknown(serde_json::Error),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::Io(error) => write!(f, "the connection failed: {error}"),
            WireError::TooLong { length, limit } => {
                write!(f, "a message of {length} bytes, more than {limit}")
            }
            WireError::Unknown(error) => write!(f, "a message that is not understood: {error}"),
        }
    }
}

impl std::error::Error for WireError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            WireError::Io(error) => Some(error),
            WireError::Unknown(error) => Some(error),
            WireError::TooLong { .. } => None,
        }
    }
}

impl From<io::Error> for WireError {
    fn from(error: io::Error) -> WireError {
        WireError::Io(error)
    }
}

impl<T> Frame<T> {
    /// A message without bytes beside it.
    pub fn new(head: T) -> Frame<T> {
        Frame { head, body: Vec::new() }
    }

    pub fn with(head: T, body: Vec<u8>) -> Frame<T> {
        Frame { head, body }
    }
}

impl<T: Serialize> Frame<T> {
    /// Sends the message, or nothing of it when it is too long.
    pub fn write(&self, out: &mut impl Write) -> Result<(), WireError> {
        let head = serde_json::to_vec(&self.head).map_err(WireError::Unknown)?;
        let lengths = [
            within(head.len() as u64, limits::HEAD)?,
            within(self.body.len() as u64, limits::BODY)?,
        ];
        for length in lengths {
            out.write_all(&length.to_le_bytes())?;
        }
        out.write_all(&head)?;
        out.write_all(&self.body)?;
        out.flush()?;
        Ok(())
    }
}

impl<T: DeserializeOwned> Frame<T> {
    /// The next message; none when the other side closed the connection between two.
    pub fn read(from: &mut impl Read) -> Result<Option<Frame<T>>, WireError> {
        let mut lengths = [0u8; 8];
        let mut filled = 0;
        while filled < lengths.len() {
            match from.read(&mut lengths[filled..]) {
                Ok(0) if filled == 0 => return Ok(None),
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
                Ok(n) => filled += n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        let [a, b, c, d, e, f, g, h] = lengths;
        let head = within(u32::from_le_bytes([a, b, c, d]).into(), limits::HEAD)?;
        let body = within(u32::from_le_bytes([e, f, g, h]).into(), limits::BODY)?;
        let head = bytes(from, head)?;
        let body = bytes(from, body)?;
        Ok(Some(Frame {
            head: serde_json::from_slice(&head).map_err(WireError::Unknown)?,
            body,
        }))
    }
}

/// `length` if it keeps `limit`.
fn within(length: u64, limit: usize) -> Result<u32, WireError> {
    let limit = limit as u64;
    u32::try_from(length)
        .ok()
        .filter(|_| length <= limit)
        .ok_or(WireError::TooLong { length, limit })
}

/// The next `length` bytes; the memory grows with what arrives, not with what was announced.
fn bytes(from: &mut impl Read, length: u32) -> Result<Vec<u8>, WireError> {
    let mut bytes = Vec::new();
    let read = from.take(length.into()).read_to_end(&mut bytes)?;
    if read < length as usize {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Call, Failure, ToApp, ToService};

    fn sent(frame: &Frame<ToService>) -> Vec<u8> {
        let mut bytes = Vec::new();
        frame.write(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn messages_come_out_as_they_went_in_until_the_other_side_closes() {
        let first = Frame::new(ToService::Hello { version: 7 });
        let second = Frame::with(
            ToService::Call {
                id: 1,
                call: Call::Prepare,
            },
            vec![0, 1, 255],
        );
        let bytes = [sent(&first), sent(&second)].concat();
        let mut from = bytes.as_slice();
        assert_eq!(Frame::read(&mut from).unwrap(), Some(first));
        assert_eq!(Frame::read(&mut from).unwrap(), Some(second));
        assert_eq!(Frame::<ToService>::read(&mut from).unwrap(), None);
    }

    #[test]
    fn a_message_that_ends_early_is_an_error() {
        let bytes = sent(&Frame::with(ToService::Hello { version: 7 }, vec![1, 2, 3]));
        for end in 1..bytes.len() {
            let read = Frame::<ToService>::read(&mut &bytes[..end]);
            assert!(matches!(read, Err(WireError::Io(_))), "{end}: {read:?}");
        }
    }

    /// Fails the test when anything after the lengths is read.
    struct OnlyLengths([u8; 8], usize);

    impl Read for OnlyLengths {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            assert!(self.1 < 8, "the reader went on after the lengths");
            let n = into.len().min(8 - self.1);
            into[..n].copy_from_slice(&self.0[self.1..self.1 + n]);
            self.1 += n;
            Ok(n)
        }
    }

    #[test]
    fn an_oversized_message_is_refused_by_its_lengths_alone() {
        let lengths = |head: u32, body: u32| {
            let mut all = [0; 8];
            all[..4].copy_from_slice(&head.to_le_bytes());
            all[4..].copy_from_slice(&body.to_le_bytes());
            OnlyLengths(all, 0)
        };
        let (head, body) = (
            u32::try_from(limits::HEAD).unwrap() + 1,
            u32::try_from(limits::BODY).unwrap() + 1,
        );
        for mut from in [lengths(head, 0), lengths(2, body), lengths(u32::MAX, u32::MAX)] {
            let read = Frame::<ToApp>::read(&mut from);
            assert!(matches!(read, Err(WireError::TooLong { .. })), "{read:?}");
        }
        let long = Frame::new(ToApp::Done {
            id: 1,
            outcome: Err(Failure::Trapped("x".repeat(limits::HEAD))),
        });
        let mut out = Vec::new();
        assert!(matches!(long.write(&mut out), Err(WireError::TooLong { .. })));
        assert!(out.is_empty());
    }

    #[test]
    fn json_that_is_no_message_is_refused() {
        for json in ["", "{}", "{\"Hello\":{}}", "[[[[", &"[".repeat(10_000)] {
            let mut bytes = u32::try_from(json.len()).unwrap().to_le_bytes().to_vec();
            bytes.extend([0; 4]);
            bytes.extend(json.as_bytes());
            let read = Frame::<ToService>::read(&mut bytes.as_slice());
            assert!(matches!(read, Err(WireError::Unknown(_))), "{json:.20}: {read:?}");
        }
    }
}
