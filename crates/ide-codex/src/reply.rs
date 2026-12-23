//! The answer to a request of the client, once the server sends it.

use ide_agent_core::{Answering, Callback};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{CodexError, SessionError};

/// The answer to a request, once it comes; dropping it leaves the request running. A callback runs on a thread of its
/// own that starts with the answer, so it may block.
pub type Reply<T> = ide_agent_core::Reply<T, SessionError>;

/// How a result of the wire turns into what the caller gets.
pub(crate) type Read<T> = ide_agent_core::reply::Read<T, SessionError>;

const CALLBACK: Callback = Callback::Thread("codex-reply");

/// What answers a request, and its reply.
pub(crate) fn pair<T>(read: Read<T>) -> (Answering<SessionError>, Reply<T>) {
    ide_agent_core::reply::pair(read, CALLBACK)
}

/// The result as the type `T` the protocol describes.
pub(crate) fn typed<T: DeserializeOwned>(value: Value) -> Result<T, SessionError> {
    serde_json::from_value(value).map_err(|e| SessionError::Own(CodexError::Malformed(e.to_string())))
}

/// A result that carries nothing.
pub(crate) fn unit(_: Value) -> Result<(), SessionError> {
    Ok(())
}

/// The result as it came.
pub(crate) fn raw(value: Value) -> Result<Value, SessionError> {
    Ok(value)
}
