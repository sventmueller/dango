//! The answer to a request of the client, once the server sends it.

use std::time::Duration;

use ide_agent_core::{Answering, Callback};
use serde_json::Value;

use super::SessionError;

/// The answer to a request, once it comes; dropping it leaves the request running. A callback runs on a thread of its
/// own that starts with the answer, so it may block.
pub type Reply<T> = ide_agent_core::Reply<T, SessionError>;

/// How a result of the wire turns into what the caller gets.
pub(crate) type Read<T> = ide_agent_core::reply::Read<T, SessionError>;

const CALLBACK: Callback = Callback::Thread("opencode-reply");

/// How much longer than its request a reply waits, should the request's thread hang.
const SLACK: Duration = Duration::from_secs(5);

/// A result that carries nothing.
pub(crate) fn unit(_: Value) -> Result<(), SessionError> {
    Ok(())
}

/// The result as it came.
pub(crate) fn raw(value: Value) -> Result<Value, SessionError> {
    Ok(value)
}

/// What answers a request that may take up to `timeout`, and its reply.
pub(super) fn pair<T>(read: Read<T>, timeout: Duration) -> (Answering<SessionError>, Reply<T>) {
    let (answering, reply) = ide_agent_core::reply::pair(read, CALLBACK);
    answering.expire_after(timeout + SLACK);
    (answering, reply)
}

/// A reply that already failed with `error`.
pub(super) fn failed<T: 'static>(error: SessionError, read: Read<T>) -> Reply<T> {
    Reply::failed(error, read, CALLBACK)
}
