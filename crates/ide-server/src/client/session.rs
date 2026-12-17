//! The calls a client makes about the server's agent sessions, typed: a sign of life (E434), the one list of the
//! sessions (E430), and the calls under the client's own id, which the server runs once (E424, E428). A server older
//! than [`SESSIONS_PROTOCOL`] gets the calls it knows, without that promise (R158).

use std::time::Duration;

use ide_session::{Command, HandleCall, HandleReply, LaunchError, PortableLaunch, Reply as SessionReply};
use ide_wire::{Call, Reply, SESSIONS_PROTOCOL, SessionEntry};
use serde::de::DeserializeOwned;

use super::{AskError, Client};

/// What became of a call to a session.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionOutcome<T> {
    Answered(T),
    /// The server runs no such session.
    Absent,
    /// The call of that id still runs; asking again under the same id gets its answer.
    Running,
    /// The call may or may not have taken effect, as the server stopped while it ran; it is not run again.
    Unclear(String),
    /// The call did not run, with the server's reason.
    Refused(String),
    /// No answer came in time, or the connection ended after the call went out; asking again under the same id gets
    /// its answer without running it twice.
    Unanswered,
    /// The connection was closed before the call went out: the server is not reachable now.
    NotSent,
    /// The server could not read the call.
    Unsupported(String),
    /// The answer could not be read here.
    Unreadable(String),
}

impl<T> SessionOutcome<T> {
    /// Whether asking again under the same id may tell more.
    pub fn is_open(&self) -> bool {
        matches!(self, SessionOutcome::Running | SessionOutcome::Unanswered)
    }
}

impl Client {
    /// Whether the server takes the calls of this module under a client's id and runs each once.
    pub fn keeps_ids(&self) -> bool {
        self.speaks(SESSIONS_PROTOCOL)
    }

    /// Asks the server for a sign of life and gives its instance, which changes with every start; an older server is
    /// asked for its status instead.
    pub fn ping(&self, wait: Duration) -> Result<String, AskError> {
        let call = if self.keeps_ids() { Call::Ping } else { Call::Status };
        match self.ask(call, wait)? {
            Reply::Pong { instance } => Ok(instance),
            Reply::Status(status) => Ok(status.instance),
            other => Err(unexpected(&other)),
        }
    }

    /// Every session the server runs with its agent's id, in one call; an older server is asked session by session.
    pub fn session_list(&self, wait: Duration) -> Result<Vec<SessionEntry>, AskError> {
        if self.keeps_ids() {
            return match self.ask(Call::SessionList, wait)? {
                Reply::SessionList(entries) => Ok(entries),
                other => Err(unexpected(&other)),
            };
        }
        let ids = match self.ask(Call::Sessions, wait)? {
            Reply::Sessions(ids) => ids,
            other => return Err(unexpected(&other)),
        };
        let call = serde_json::to_string(&HandleCall::SessionId).unwrap_or_default();
        Ok((ids.into_iter())
            .map(|id| {
                let asked = self.ask(Call::SessionHandle { id, call: call.clone() }, wait);
                let resume = match outcome::<HandleReply>(asked) {
                    SessionOutcome::Answered(HandleReply::Text(resume)) => resume,
                    _ => None,
                };
                SessionEntry {
                    id,
                    resume,
                    parked: false,
                }
            })
            .collect())
    }

    /// Starts `launch` under the client's `key`, made before the first try: asking again with the same key starts no
    /// second session (E428). Gives the server's number of the session or why it did not start.
    pub fn start_once(
        &self,
        key: &str,
        launch: &PortableLaunch,
        wait: Duration,
    ) -> SessionOutcome<Result<u64, LaunchError>> {
        let launch = match serde_json::to_string(launch) {
            Ok(launch) => launch,
            Err(error) => return SessionOutcome::Refused(error.to_string()),
        };
        let call = match self.keeps_ids() {
            true => Call::StartSessionOnce {
                key: key.to_owned(),
                launch,
            },
            false => Call::StartSession(launch),
        };
        outcome(self.ask(call, wait))
    }

    /// Runs `command` on session `id` under the client's id `once`, made before the first try (E424).
    pub fn command_once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> SessionOutcome<SessionReply> {
        let command = match serde_json::to_string(command) {
            Ok(command) => command,
            Err(error) => return SessionOutcome::Refused(error.to_string()),
        };
        let call = match self.keeps_ids() {
            true => Call::SessionOnce {
                id,
                command,
                once: once.to_owned(),
            },
            false => Call::Session { id, command },
        };
        outcome(self.ask(call, wait))
    }

    /// Runs `call` on the handle of session `id` under the client's id `once`, as [`Client::command_once`].
    pub fn handle_once(&self, id: u64, once: &str, call: &HandleCall, wait: Duration) -> SessionOutcome<HandleReply> {
        let call = match serde_json::to_string(call) {
            Ok(call) => call,
            Err(error) => return SessionOutcome::Refused(error.to_string()),
        };
        let call = match self.keeps_ids() {
            true => Call::SessionHandleOnce {
                id,
                call,
                once: once.to_owned(),
            },
            false => Call::SessionHandle { id, call },
        };
        outcome(self.ask(call, wait))
    }
}

fn unexpected(reply: &Reply) -> AskError {
    AskError::Unreadable(format!("an answer the call does not take: {reply:?}"))
}

/// What the server's answer `asked` to a session call says.
pub(crate) fn outcome<T: DeserializeOwned>(asked: Result<Reply, AskError>) -> SessionOutcome<T> {
    match asked {
        Ok(Reply::Answer(Some(text))) => match serde_json::from_str(&text) {
            Ok(answer) => SessionOutcome::Answered(answer),
            Err(error) => SessionOutcome::Unreadable(error.to_string()),
        },
        Ok(Reply::Answer(None)) => SessionOutcome::Absent,
        asked => outcome_of(asked),
    }
}

/// What an answer to a call under a client's id says beyond the answer itself: that it runs, ended unclear, was
/// refused or got no answer.
pub(crate) fn outcome_of<T>(asked: Result<Reply, AskError>) -> SessionOutcome<T> {
    match asked {
        Ok(Reply::Running) => SessionOutcome::Running,
        Ok(Reply::Unclear { reason }) => SessionOutcome::Unclear(reason),
        Ok(other) => SessionOutcome::Unreadable(unexpected(&other).to_string()),
        Err(AskError::Refused(reason)) if reason == crate::agents::UNKNOWN => SessionOutcome::Unclear(reason),
        Err(AskError::Refused(reason)) => SessionOutcome::Refused(reason),
        Err(AskError::NotSent) => SessionOutcome::NotSent,
        Err(AskError::Closed | AskError::Expired) => SessionOutcome::Unanswered,
        Err(AskError::Unsupported(reason)) => SessionOutcome::Unsupported(reason),
        Err(AskError::Unreadable(reason)) => SessionOutcome::Unreadable(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_answer_of_the_server_is_told_apart() {
        let answered: SessionOutcome<u64> = outcome(Ok(Reply::Answer(Some("4".into()))));
        assert_eq!(answered, SessionOutcome::Answered(4));
        assert_eq!(outcome::<u64>(Ok(Reply::Answer(None))), SessionOutcome::Absent);
        assert!(outcome::<u64>(Ok(Reply::Running)).is_open());
        assert_eq!(
            outcome::<u64>(Ok(Reply::Unclear { reason: "r".into() })),
            SessionOutcome::Unclear("r".into())
        );
        assert_eq!(
            outcome::<u64>(Err(AskError::Refused(crate::agents::UNKNOWN.into()))),
            SessionOutcome::Unclear(crate::agents::UNKNOWN.into()),
            "an older server's word for an unknown end is unclear as well"
        );
        assert_eq!(
            outcome::<u64>(Err(AskError::Refused("busy".into()))),
            SessionOutcome::Refused("busy".into())
        );
        assert_eq!(outcome::<u64>(Err(AskError::NotSent)), SessionOutcome::NotSent);
        assert!(outcome::<u64>(Err(AskError::Expired)).is_open());
        assert!(outcome::<u64>(Err(AskError::Closed)).is_open());
        assert!(matches!(
            outcome::<u64>(Ok(Reply::Answer(Some("\"x\"".into())))),
            SessionOutcome::Unreadable(_)
        ));
        assert!(matches!(outcome::<u64>(Ok(Reply::Done)), SessionOutcome::Unreadable(_)));
        assert_eq!(
            outcome::<u64>(Err(AskError::Unsupported("u".into()))),
            SessionOutcome::Unsupported("u".into())
        );
    }
}
