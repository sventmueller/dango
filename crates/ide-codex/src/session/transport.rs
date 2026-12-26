//! Bounded writes and outstanding requests for the app-server's stdio transport.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use ide_agent_core::{Answering, WriteError};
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
    reply: Answering<SessionError>,
    after: Option<After>,
}

impl Pending {
    fn complete(self, result: ResultValue, shared: &Arc<Shared>) {
        if let Some(after) = self.after {
            after(&result, shared);
        }
        self.reply.answer(result);
    }
}

/// Reports that `what` failed with `error`, unless only the session is over, which its own end tells.
pub(super) fn report(what: &str, error: &SessionError) {
    if *error != SessionError::Closed {
        ide_core::diag::report(&format!("codex: {what}"), error);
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

    /// [`Shared::submit`] for a caller who hears of a refusal through the reply alone.
    pub(super) fn call<T>(
        self: &Arc<Self>,
        method: &str,
        params: Value,
        after: Option<After>,
        read: reply::Read<T>,
    ) -> Reply<T> {
        self.call_within(method, params, after, read, REQUEST_TIMEOUT)
    }

    /// [`Shared::call`] for a request the server may take up to `limit` for.
    pub(super) fn call_within<T>(
        self: &Arc<Self>,
        method: &str,
        params: Value,
        after: Option<After>,
        read: reply::Read<T>,
        limit: Duration,
    ) -> Reply<T> {
        let (reply, submitted) = self.submit(method, params, after, read, limit);
        // The reply carries the refusal too.
        drop(submitted);
        reply
    }

    /// [`Shared::call`] for a request nobody waits for: a failure is reported as `what`.
    pub(super) fn call_unwatched(self: &Arc<Self>, what: &'static str, method: &str, params: Value) {
        let after: After = Box::new(move |result, _| {
            if let Err(error) = result {
                report(what, error);
            }
        });
        drop(self.call(method, params, Some(after), reply::unit));
    }

    /// Registers a request that ends as timed out after `limit`; a response completes it before the waiting caller is
    /// notified. Refusals and timeouts also complete it, including calls whose reply handle has been dropped. Fails
    /// when the request did not go out.
    pub(super) fn submit<T>(
        self: &Arc<Self>,
        method: &str,
        params: Value,
        after: Option<After>,
        read: reply::Read<T>,
        limit: Duration,
    ) -> (Reply<T>, Result<(), SessionError>) {
        let id = self.next_id();
        let (answering, reply) = reply::pair(read);
        let request = Message::Request {
            id: Id::Number(id),
            method: method.into(),
            params,
        };
        let call = Pending {
            reply: answering,
            after,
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
        if queued.is_ok() {
            pending.insert(id, call);
            drop(pending);
            let shared = Arc::downgrade(self);
            ide_core::timer::after(limit, move || {
                if let Some(shared) = shared.upgrade() {
                    shared.answered(id, Err(SessionError::Timeout));
                }
            });
        } else {
            drop(pending);
            call.complete(queued.clone().map(|()| Value::Null), self);
        }
        (reply, queued)
    }

    /// A number no other request or side question of the session has.
    pub(super) fn next_id(&self) -> i64 {
        self.next_id.fetch_add(1, Ordering::SeqCst)
    }

    pub(super) fn answered(self: &Arc<Self>, id: i64, result: ResultValue) {
        let call = self.pending().remove(&id);
        if let Some(call) = call {
            call.complete(result, self);
        }
    }
}
