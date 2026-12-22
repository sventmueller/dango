//! Bounded writes and outstanding requests for the app-server's stdio transport.

use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ide_agent_core::WriteError;
use serde_json::Value;

use super::{Reply, SessionError, Shared, reply};
use crate::CodexError;
use crate::wire::{Id, Message};

pub(super) const WRITE_QUEUE: usize = 256;
const REQUEST_LIMIT: usize = 256;
pub(super) const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

type ResultValue = super::Answer;
pub(super) type After = Box<dyn FnOnce(&ResultValue, &Arc<Shared>) + Send>;

pub(super) struct Pending {
    reply: Sender<ResultValue>,
    after: Option<After>,
    /// When the request gives up, later than usual for a patient reply.
    deadline: Instant,
}

impl Pending {
    fn complete(self, result: ResultValue, shared: &Arc<Shared>) {
        if let Some(after) = self.after {
            after(&result, shared);
        }
        let _ = self.reply.send(result);
    }
}

impl Shared {
    pub(super) fn write(&self, message: &Message) -> Result<(), SessionError> {
        let mut line = message.encode().into_bytes();
        if self.launch.shared {
            return self.send_bytes(crate::ws::frame(crate::ws::TEXT, &line, true));
        }
        line.push(b'\n');
        self.send_bytes(line)
    }

    pub(super) fn send_bytes(&self, bytes: Vec<u8>) -> Result<(), SessionError> {
        self.writer.send(bytes).map_err(|error| match error {
            WriteError::Congested => SessionError::Own(CodexError::Congested),
            WriteError::Closed => SessionError::Closed,
        })
    }

    pub(super) fn notify(&self, method: &str, params: Value) -> Result<(), SessionError> {
        self.write(&Message::Notification {
            method: method.into(),
            params,
        })
    }

    pub(super) fn respond(&self, id: Id, result: Value) -> Result<(), SessionError> {
        self.write(&Message::Response { id, result })
    }

    /// Registers a request; a response completes it before the waiting caller is notified.
    /// Refusals and timeouts also complete it, including calls whose reply handle has been dropped.
    pub(super) fn call<T>(
        self: &Arc<Self>,
        method: &str,
        params: Value,
        after: Option<After>,
        read: reply::Read<T>,
    ) -> Reply<T> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = channel();
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        let request = Message::Request {
            id: Id::Number(id),
            method: method.into(),
            params,
        };
        let call = Pending {
            reply: tx,
            after,
            deadline,
        };
        // Hold the register until insertion so even an immediate server response finds its request.
        let mut pending = self.pending();
        let queued = if self.core.is_ended() || self.core.is_stopping() {
            Err(SessionError::Closed)
        } else if pending.len() >= REQUEST_LIMIT {
            Err(SessionError::Own(CodexError::Congested))
        } else {
            self.write(&request)
        };
        let refused = match queued {
            Ok(()) => {
                pending.insert(id, call);
                drop(pending);
                expire_after(Arc::downgrade(self), id, REQUEST_TIMEOUT);
                None
            }
            Err(error) => {
                drop(pending);
                call.complete(Err(error.clone()), self);
                Some(error)
            }
        };
        Reply {
            rx,
            refused,
            id,
            deadline,
            shared: Arc::downgrade(self),
            read,
        }
    }

    pub(super) fn answered(self: &Arc<Self>, id: i64, result: ResultValue) {
        let call = self.pending().remove(&id);
        match (call, result) {
            (Some(call), result) => call.complete(result, self),
            (None, Err(error)) => self.abandon_aside(id, error),
            (None, Ok(_)) => {}
        }
    }

    /// Lets the request `id` wait until `deadline` instead.
    pub(super) fn extend(&self, id: i64, deadline: Instant) {
        if let Some(call) = self.pending().get_mut(&id) {
            call.deadline = deadline;
        }
    }

    /// A reply that no request of the wire answers but what the session sends on the returned channel.
    pub(super) fn detached<T>(
        self: &Arc<Self>,
        timeout: Duration,
        read: reply::Read<T>,
    ) -> (Sender<ResultValue>, Reply<T>) {
        let (tx, rx) = channel();
        let reply = Reply {
            rx,
            refused: None,
            id: self.next_id.fetch_add(1, Ordering::SeqCst),
            deadline: Instant::now() + timeout,
            shared: Arc::downgrade(self),
            read,
        };
        (tx, reply)
    }

    /// Ends the request `id` with a timeout once its deadline passed.
    fn expire(self: &Arc<Self>, id: i64) {
        let left = self
            .pending()
            .get(&id)
            .map(|call| call.deadline.saturating_duration_since(Instant::now()));
        match left {
            Some(left) if !left.is_zero() => expire_after(Arc::downgrade(self), id, left),
            Some(_) => self.answered(id, Err(SessionError::Timeout)),
            None => {}
        }
    }
}

fn expire_after(shared: Weak<Shared>, id: i64, after: Duration) {
    ide_core::timer::after(after, move || {
        if let Some(shared) = shared.upgrade() {
            shared.expire(id);
        }
    });
}
