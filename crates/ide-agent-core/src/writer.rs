//! What goes to the agent's input: a bounded queue the session's calls fill without waiting, and a thread of its own
//! that writes it, so that an agent that stops reading costs a refusal, not the main thread.

use std::io::Write;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};

use ide_core::LockIgnoringPoison;

/// Why a write was not queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// Too much waits for the agent to read it.
    Congested,
    /// The input is closed.
    Closed,
}

/// The queue to the agent's input, already framed.
pub struct Writer {
    queue: Mutex<Option<SyncSender<Vec<u8>>>>,
}

impl Writer {
    /// A queue that holds up to `capacity` writes, and its other end, which [`write_all`] takes.
    pub fn new(capacity: usize) -> (Writer, Receiver<Vec<u8>>) {
        let (tx, rx) = sync_channel(capacity);
        (
            Writer {
                queue: Mutex::new(Some(tx)),
            },
            rx,
        )
    }

    /// Queues `bytes`.
    pub fn send(&self, bytes: Vec<u8>) -> Result<(), WriteError> {
        let queue = self.queue.lock_ignoring_poison();
        let queue = queue.as_ref().ok_or(WriteError::Closed)?;
        queue.try_send(bytes).map_err(|error| match error {
            TrySendError::Full(_) => WriteError::Congested,
            TrySendError::Disconnected(_) => WriteError::Closed,
        })
    }

    /// Closes the input once what is queued is written; later writes are refused.
    pub fn close(&self) {
        self.queue.lock_ignoring_poison().take();
    }
}

/// Writes what `queue` holds to `input` until the queue closes or a write fails; `label` names the path in reports.
pub fn write_all(mut input: impl Write, queue: &Receiver<Vec<u8>>, label: &str) {
    while let Ok(bytes) = queue.recv() {
        if let Err(error) = input.write_all(&bytes).and_then(|()| input.flush()) {
            if error.kind() != std::io::ErrorKind::BrokenPipe {
                ide_core::diag::report(&format!("{label}: writing to the agent"), error);
            }
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_queue_refuses_and_a_closed_one_ends_the_writer() {
        let (writer, queue) = Writer::new(1);
        assert_eq!(writer.send(b"one\n".to_vec()), Ok(()));
        assert_eq!(writer.send(b"two\n".to_vec()), Err(WriteError::Congested));
        writer.close();
        assert_eq!(writer.send(b"three\n".to_vec()), Err(WriteError::Closed));
        let mut written = Vec::new();
        write_all(&mut written, &queue, "test");
        assert_eq!(written, b"one\n");
    }
}
