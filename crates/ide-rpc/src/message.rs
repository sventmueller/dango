//! What names a message of a transport, and why one is not taken.

/// The number of a call or message of one transport, which its answer carries back; never reused while the transport
/// runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(i64);

impl RequestId {
    /// The id an answer named by `number` on the wire.
    pub const fn new(number: i64) -> RequestId {
        RequestId(number)
    }

    /// The number the id goes on the wire as.
    pub const fn get(self) -> i64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// The writer queue is full, by count or by bytes: the other side stopped reading or reads too slowly.
    Congested,
    /// The message is larger than the other side said it takes; nothing of it went out.
    TooLarge,
    Closed,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SendError::Congested => "the other side stopped reading",
            SendError::TooLarge => "the message is larger than the other side takes",
            SendError::Closed => "the connection is closed",
        })
    }
}

impl std::error::Error for SendError {}
