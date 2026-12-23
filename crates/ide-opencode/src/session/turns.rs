//! The user's messages on their way to OpenCode: each starts a turn or goes into the one under way
//! (`delivery: steer`), and never do two start one each.

use std::sync::Arc;
use std::time::SystemTime;

use ide_agent_core::acceptance::unclear_words;
use ide_agent_core::mapping::title_from_prompt;
use ide_agent_core::{Acceptance, AgentSession, Turn};
use ide_core::explain::Explain;
use ide_thread::{ErrorKind, Update, UserMessage};
use serde_json::{Value, json};

use super::{After, Event, OpenCodeError, Session, SessionError, Shared, State, payload, unit};

/// What went to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sent {
    /// A message that starts a turn.
    Start,
    /// A message for the turn under way.
    Steer,
    /// A command, which starts a turn; the event stream names the message it sends, not the answer.
    Command,
}

/// The turn kept for a message whose attachments are being read, given back when the message does not go out.
struct Reserved<'a> {
    shared: &'a Arc<Shared>,
    held: bool,
}

impl Drop for Reserved<'_> {
    fn drop(&mut self) {
        if self.held {
            self.shared.core.state().mapper.turn.release();
        }
    }
}

impl Session {
    /// Sends `message`: it starts a turn, or while one runs, is added to it (`delivery: steer`).
    pub fn send(&self, message: UserMessage) -> Result<(), SessionError> {
        self.send_read(message, crate::prompt::body)
    }

    /// Sends `message` as the body `read` makes of it and its attachments.
    fn send_read(
        &self,
        message: UserMessage,
        read: impl FnOnce(&UserMessage, bool, &std::path::Path) -> Value,
    ) -> Result<(), SessionError> {
        if self.is_ended() {
            return Err(SessionError::Closed);
        }
        let path = self.shared.session_path("/prompt")?;
        let (mut reserved, images) = {
            let mut state = self.shared.core.state();
            let held = state.mapper.turn.reserve();
            if !held && state.mapper.turn.id().is_none() {
                return Err(SessionError::Busy);
            }
            let shared = &self.shared;
            (Reserved { shared, held }, state.caps.images())
        };
        // Attached files are read here, so the state stays unlocked for the event stream meanwhile.
        let mut body = read(&message, images, &self.shared.launch.cwd);
        if self.is_ended() {
            return Err(SessionError::Closed);
        }
        let (sent, key) =
            (self.shared.core).try_change(|state| hand_over(state, &message, std::mem::take(&mut reserved.held)))?;
        if sent == Sent::Steer {
            body["delivery"] = json!("steer");
        }
        let after = turn_after(sent, key);
        drop(self.shared.call("POST", path, Some(body), Some(after), unit));
        Ok(())
    }
}

/// Takes `message` for the turn it starts or for the one under way; `ours` says that the turn was kept for it.
pub(super) fn hand_over(
    state: &mut State,
    message: &UserMessage,
    ours: bool,
) -> Result<(Vec<Update>, (Sent, String)), SessionError> {
    let (sent, (key, updates)) = match &state.mapper.turn {
        Turn::Accepted { .. } | Turn::Running { .. } => (Sent::Steer, state.mapper.steered(message, SystemTime::now())),
        Turn::Starting { .. } => return Err(SessionError::Busy),
        Turn::Reserved { .. } if !ours => return Err(SessionError::Busy),
        Turn::Reserved { .. } | Turn::Idle => {
            state.command = None;
            (Sent::Start, begin(state, message))
        }
    };
    state.prompts.hand(&key);
    Ok((updates, (sent, key)))
}

/// Starts a turn with the user's `message`, which also names a thread without a title; the message's key comes first.
pub(super) fn begin(state: &mut State, message: &UserMessage) -> (String, Vec<Update>) {
    let title = title_from_prompt(&state.thread, message);
    let (key, begun) = state.mapper.begin_turn(message, SystemTime::now());
    (key, title.into_iter().chain(begun).collect())
}

/// What follows the answer to the request of the user's entry `key`: an answer that names the message chains it to
/// the entry for rewinding; a refusal is shown and ends a turn that never began.
pub(super) fn turn_after(sent: Sent, key: String) -> After {
    Box::new(move |result, shared| {
        let settled = shared.core.change(|state| {
            let settled = state.prompts.settle(&key, sign(result));
            let updates = match result {
                Ok(answer) => {
                    let prompted: crate::json::Data<payload::Prompted> = ide_agent_core::json::read(answer);
                    let id = prompted.data.id.filter(|_| sent != Sent::Command);
                    let over = id.as_ref().is_some_and(|id| state.worked.contains(id));
                    let mut updates = Vec::new();
                    if over && state.mapper.turn.refused(&key) {
                        updates.extend(state.mapper.abandon(SystemTime::now()));
                    } else if sent != Sent::Steer {
                        state.mapper.turn.answered(&key, ());
                    }
                    updates.extend(id.map(|id| named(state, key, &id)));
                    updates
                }
                Err(error) => refused(state, sent, &key, error),
            };
            (updates, settled)
        });
        if settled {
            shared.core.emit(Event::Changed(Vec::new()));
        }
    })
}

/// Names OpenCode's message `id` for the entry `key`; where the messages read again meanwhile show it already, the
/// entry goes, so that it shows once.
fn named(state: &State, key: String, id: &str) -> Update {
    if state.thread.entry_by_key(&format!("user:{id}")).is_some() {
        return Update::Remove { key };
    }
    crate::mapping::chain(key, id)
}

/// Shows that the request of the entry `key` failed with `error`, and ends the turn it did not start.
fn refused(state: &mut State, sent: Sent, key: &str, error: &SessionError) -> Vec<Update> {
    let words = match sign(&Err(error.clone())) {
        Acceptance::Unclear if sent != Sent::Command => format!("{} ({})", unclear_words(), error.explain()),
        _ => error.explain(),
    };
    let now = SystemTime::now();
    let mut updates = state.mapper.error(ErrorKind::Api, words, now);
    if sent != Sent::Steer {
        state.command = None;
        if state.mapper.turn.refused(key) {
            updates.extend(state.mapper.abandon(now));
        }
    }
    updates
}

/// What the answer `result` to a message says of it: the server answers once it has durably admitted the message, or
/// with an error of the request where it did not; a failure of the server itself or no readable answer leaves open
/// whether it has it.
fn sign(result: &Result<Value, SessionError>) -> Acceptance {
    match result {
        Ok(_) => Acceptance::Taken,
        Err(SessionError::Own(OpenCodeError::Server(error))) if error.status < 500 => Acceptance::Refused,
        Err(_) => Acceptance::Unclear,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ide_agent_core::PromptSigns;
    use ide_agent_core::testing::message;
    use ide_thread::{EntryKind, Lane, Status};

    use super::super::{ServerError, events, stub};
    use super::*;

    fn status(status: u16) -> SessionError {
        SessionError::Own(OpenCodeError::Server(ServerError {
            status,
            tag: None,
            message: "no".into(),
        }))
    }

    fn sent(session: &Session) -> usize {
        session.with_thread(|thread| {
            let entries = thread.entries(&Lane::Main);
            entries
                .iter()
                .filter(|entry| matches!(entry.kind, EntryKind::UserMessage(_)))
                .count()
        })
    }

    #[test]
    fn a_message_is_taken_by_the_servers_answer_alone() {
        let answered = |result: Result<Value, SessionError>| {
            let (session, supervisor, _dir) = stub::idle("opencode-signs");
            session.shared.core.state().prompts.hand("user-1");
            assert_eq!(session.handed().as_deref(), Some("user-1"));
            assert_eq!(session.acceptance("user-1"), Acceptance::Open, "sending it is no sign");
            turn_after(Sent::Steer, "user-1".into())(&result, &session.shared);
            let found = session.acceptance("user-1");
            let told = format!("{:?}", session.snapshot().entries(&Lane::Main));
            supervisor.stop(session.process(), Duration::ZERO);
            (found, told.contains("ist unklar"))
        };
        assert_eq!(answered(Ok(json!({"data": {}}))), (Acceptance::Taken, false));
        assert_eq!(answered(Err(status(409))), (Acceptance::Refused, false));
        assert_eq!(answered(Err(status(500))), (Acceptance::Unclear, true));
        assert_eq!(answered(Err(SessionError::Timeout)), (Acceptance::Unclear, true));
    }

    #[test]
    fn a_message_sent_while_another_is_read_starts_no_second_turn() {
        let (session, supervisor, _dir) = stub::idle("opencode-two-prompts");
        let second = session.clone();
        let first = session.send_read(message("one"), |_, _, _| {
            assert_eq!(second.send(message("two")), Err(SessionError::Busy));
            assert_eq!(second.run_command("init", ""), Err(SessionError::Busy));
            json!({"text": "one"})
        });
        assert_eq!(first, Ok(()));
        assert_eq!(sent(&session), 1);
        supervisor.stop(session.process(), Duration::ZERO);
    }

    #[test]
    fn a_message_that_could_not_be_read_gives_the_turn_back() {
        let (session, supervisor, _dir) = stub::idle("opencode-unread");
        let failed = ide_core::lane::contained(|| session.send_read(message("one"), |_, _, _| panic!("reading")));
        assert!(failed.is_none());
        assert!(session.shared.core.state().mapper.turn.is_idle());
        assert_eq!(sent(&session), 0);
        supervisor.stop(session.process(), Duration::ZERO);
    }

    #[test]
    fn a_message_joins_a_turn_that_began_while_it_was_read() {
        let (session, supervisor, _dir) = stub::idle("opencode-joins");
        let shared = session.shared.clone();
        let begun = json!({"type": "session.execution.started", "data": {"sessionID": stub::OWN}});
        let joined = session.send_read(message("one"), |_, _, _| {
            events::on_event(&shared, &begun);
            json!({"text": "one"})
        });
        assert_eq!(joined, Ok(()));
        assert!(session.shared.core.state().mapper.is_running());
        supervisor.stop(session.process(), Duration::ZERO);
    }

    #[test]
    fn a_stop_while_the_message_is_read_waits_for_the_turn() {
        let (session, supervisor, _dir) = stub::idle("opencode-stop-early");
        let shared = session.shared.clone();
        let key = {
            let mut state = shared.core.state();
            assert!(state.mapper.turn.reserve());
            drop(state);
            session.cancel();
            state = shared.core.state();
            begin(&mut state, &message("one")).0
        };
        turn_after(Sent::Start, key)(&Ok(json!({"data": {}})), &shared);
        assert!(shared.core.state().mapper.turn.awaited().stop);
        supervisor.stop(session.process(), Duration::ZERO);
    }

    #[test]
    fn a_refusal_ends_only_the_turn_that_never_began() {
        let (session, supervisor, _dir) = stub::idle("opencode-refused");
        let shared = session.shared.clone();
        let start = || {
            let (key, updates) = begin(&mut shared.core.state(), &message("one"));
            shared.core.apply(updates);
            key
        };
        turn_after(Sent::Start, start())(&Err(status(409)), &shared);
        assert_eq!(session.with_thread(ide_thread::Thread::status), Status::Idle);
        let key = start();
        let begun = json!({"type": "session.execution.started", "data": {"sessionID": stub::OWN}});
        events::on_event(&shared, &begun);
        turn_after(Sent::Start, key)(&Err(SessionError::Timeout), &shared);
        assert_eq!(session.with_thread(ide_thread::Thread::status), Status::Running);
        supervisor.stop(session.process(), Duration::ZERO);
    }
}
