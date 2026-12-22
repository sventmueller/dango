//! What a session does on the user's command beyond a prompt: OpenCode's own commands, which run as a turn, text
//! generated aside from the conversation, compacting, renaming, archiving and deleting the session.

use ide_agent_core::AgentSession;
use ide_thread::{Update, UserMessage};
use serde_json::{Value, json};

use super::{After, Reply, SLOW_CALL, Session, SessionError, begin, turn_after, unit};
use crate::manage;

/// What the thread shows the user typed for the command `name` with `text`.
fn typed(name: &str, text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        format!("/{name}")
    } else {
        format!("/{name} {text}")
    }
}

impl Session {
    /// Runs OpenCode's command `name`, one of `Capabilities::commands`, with `text` as its arguments. Its turn runs
    /// as a prompt's does: the thread shows `/name text` and the turn's events; the call only starts it. The entry
    /// learns OpenCode's id of the message the command sends from the event stream, which rewinding needs; a command
    /// that sends none leaves the entry without one, so it cannot be rewound to.
    pub fn run_command(&self, name: &str, text: &str) -> Result<(), SessionError> {
        if self.is_ended() {
            return Err(SessionError::Closed);
        }
        let path = self.shared.session_path("/command")?;
        let message = UserMessage {
            text: typed(name, text),
            ..UserMessage::default()
        };
        let updates = {
            let mut state = self.shared.core.state();
            if state.starting || state.mapper.is_running() {
                return Err(SessionError::Busy);
            }
            let updates = begin(&mut state, &message);
            state.command = crate::mapping::user_key(&updates);
            updates
        };
        self.shared.core.apply(updates);
        let body = json!({"name": name, "text": text});
        drop(
            self.shared
                .call("POST", path, Some(body), Some(turn_after(false, None)), unit),
        );
        Ok(())
    }

    /// Text OpenCode writes to `prompt` from the session's context without adding to its history, such as an aside
    /// to a question; its tokens and cost count to the session. The answer comes once the text is whole.
    pub fn generate(&self, prompt: &str) -> Reply<String> {
        match self.shared.session_path("/generate") {
            Ok(path) => self.shared.call_within(
                "POST",
                path,
                Some(json!({"prompt": prompt})),
                None,
                manage::generated,
                SLOW_CALL,
            ),
            Err(error) => Reply::failed(error, manage::generated),
        }
    }

    /// Asks OpenCode to summarise the session's history, ahead of its next model call; the event stream shows it.
    /// The thread shows the session compacting from now until the compaction ended or failed, also when no turn runs.
    pub fn compact(&self) -> Reply<()> {
        let path = match self.shared.session_path("/compact") {
            Ok(path) => path,
            Err(error) => return Reply::failed(error, unit),
        };
        let updates = self.shared.core.state().mapper.set_compacting(true);
        self.shared.core.apply(updates);
        let after: After = Box::new(|result, shared| {
            if result.is_err() {
                let updates = shared.core.state().mapper.set_compacting(false);
                shared.core.apply(updates);
            }
        });
        self.shared.call("POST", path, Some(json!({})), Some(after), unit)
    }

    fn update(&self, body: Value, after: Option<After>) -> Reply<()> {
        match self.shared.session_path("") {
            Ok(path) => self.shared.call("PATCH", path, Some(body), after, unit),
            Err(error) => Reply::failed(error, unit),
        }
    }

    /// Gives the session `title`, which the thread then shows too.
    pub fn rename(&self, title: &str) -> Reply<()> {
        let shown = title.to_string();
        let after: After = Box::new(move |result, shared| {
            if result.is_ok() && !shown.is_empty() {
                shared.core.apply(vec![Update::Title(shown)]);
            }
        });
        self.update(json!({"title": title}), Some(after))
    }

    /// Archives the session, which lists it among the archived ones; a command or prompt to it restores it.
    pub fn archive(&self) -> Reply<()> {
        self.update(json!({"archived": true}), None)
    }

    /// Deletes the stored session and the sessions it started, such as its subagents'; the server keeps running and
    /// answers the session's calls from then on as not found.
    pub fn remove(&self) -> Reply<()> {
        self.session_call("DELETE", "", None, unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(status: u16, tag: Option<&str>) -> SessionError {
        SessionError::Own(crate::OpenCodeError::Server(super::super::ServerError {
            status,
            tag: tag.map(str::to_string),
            message: String::new(),
        }))
    }

    #[test]
    fn a_missing_route_or_release_is_unsupported_and_a_missing_thing_is_not() {
        assert!(server(404, None).is_unsupported());
        assert!(server(404, Some("RouteNotFound")).is_unsupported());
        assert!(server(405, None).is_unsupported());
        assert!(
            SessionError::Own(crate::OpenCodeError::Unsupported {
                found: None,
                tested: crate::TESTED
            })
            .is_unsupported()
        );
        assert!(!server(404, Some("SessionNotFoundError")).is_unsupported());
        assert!(!server(404, Some("CommandNotFoundError")).is_unsupported());
        assert!(!server(500, None).is_unsupported());
        assert!(!SessionError::Timeout.is_unsupported());
    }

    #[test]
    fn a_command_shows_as_typed() {
        assert_eq!(typed("init", ""), "/init");
        assert_eq!(typed("review", "  main "), "/review main");
    }
}
