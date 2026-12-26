//! A question beside the conversation (E146, `docs/acp.md`), asked in a fork of the session whose output the main
//! thread never sees and whose tool calls are refused.

use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema as acp;

use super::{AcpError, SETTING, Session, SessionError, Shared, State, ask};

/// How long a question beside the conversation may take.
const ASIDE: Duration = Duration::from_secs(300);

/// What gets the answer to a question beside the conversation.
type Answered = Box<dyn FnOnce(Result<String, SessionError>) + Send>;

/// A fork of the session that answers a question beside the conversation.
pub(super) struct Side {
    /// The fork's id, once the agent forked; none while it forks.
    pub(super) session: Option<acp::SessionId>,
    /// What the agent said in it so far.
    text: String,
}

impl Side {
    /// Whether `session` is this fork.
    pub(super) fn is(&self, session: &acp::SessionId) -> bool {
        self.session.as_ref() == Some(session)
    }

    /// Takes in `update` of the fork: its words; the rest stays out of the thread.
    pub(super) fn take(&mut self, update: &acp::SessionUpdate) {
        if let acp::SessionUpdate::AgentMessageChunk(chunk) = update
            && let acp::ContentBlock::Text(text) = &chunk.content
        {
            self.text.push_str(&text.text);
        }
    }
}
impl Session {
    /// Asks `question` in a fork of the session, which neither shows in the thread nor runs tools; `done` gets the
    /// agent's words on a worker thread. One question at a time.
    pub fn ask_aside(
        &self,
        question: &str,
        done: impl FnOnce(Result<String, SessionError>) + Send + 'static,
    ) -> Result<(), SessionError> {
        if !self.capabilities().fork {
            return Err(SessionError::Own(AcpError::Agent(
                "session/fork is not offered".to_string(),
            )));
        }
        let (connection, session) = self.ready()?;
        {
            // Taken before the fork is asked for, so a second question waits for this one to end.
            let mut state = self.shared.core.state();
            if state.side.is_some() {
                return Err(SessionError::Own(AcpError::Agent(
                    "a question beside the conversation is still open".to_string(),
                )));
            }
            state.side = Some(Side {
                session: None,
                text: String::new(),
            });
        }
        let shared = self.shared.clone();
        let question = question.to_string();
        let done: Answered = Box::new(done);
        let fork = acp::ForkSessionRequest::new(session, self.shared.launch.folder());
        ask(&connection, fork, Some(SETTING), move |result| match result {
            Ok(forked) => shared.ask_fork(forked.session_id, question, done),
            Err(error) => {
                shared.core.state().side = None;
                done(Err(SessionError::Own(AcpError::Agent(error.message))));
            }
        });
        Ok(())
    }
}

impl Shared {
    /// Asks `question` in the session `fork`, and lets go of it once it answered or its time is up.
    fn ask_fork(self: &Arc<Self>, fork: acp::SessionId, question: String, done: Answered) {
        if let Some(side) = self.core.state().side.as_mut() {
            side.session = Some(fork.clone());
        }
        let Some(connection) = self.connection() else {
            self.core.state().retire_fork(&fork);
            return done(Err(SessionError::Closed));
        };
        let words = vec![acp::ContentBlock::Text(acp::TextContent::new(question))];
        let prompt = acp::PromptRequest::new(fork.clone(), words);
        let shared = self.clone();
        let closing = connection.clone();
        ask(&connection, prompt, Some(ASIDE), move |result| {
            let (side, close) = {
                let mut state = shared.core.state();
                (state.retire_fork(&fork), state.caps.close)
            };
            if result.is_err() {
                shared.send_cancel(&closing, fork.clone());
            }
            if close {
                ask(&closing, acp::CloseSessionRequest::new(fork), Some(SETTING), |closed| {
                    if let Err(error) = closed
                        && !super::closed(&error)
                    {
                        ide_core::diag::report("acp: closing the session of a side question", error);
                    }
                });
            }
            let text = side.map(|side| side.text).unwrap_or_default();
            done(
                result
                    .map(|_| text)
                    .map_err(|e| SessionError::Own(AcpError::Agent(e.message))),
            );
        });
    }
}

impl State {
    /// Ends the question asked in `fork`, whose late updates and requests stay out of the thread from now on.
    fn retire_fork(&mut self, fork: &acp::SessionId) -> Option<Side> {
        self.conversation.retire(fork.clone());
        self.side.take_if(|side| side.is(fork))
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::Lane;

    use super::super::stub::{says, silent};
    use super::*;

    #[test]
    fn what_a_fork_says_after_its_time_is_up_stays_out_of_the_thread() {
        let (session, _supervisor, _dir) = silent("acp-late-fork");
        let shared = &session.shared;
        let fork = acp::SessionId::new("fork");
        {
            let mut state = shared.core.state();
            state.conversation.opened(acp::SessionId::new("main"));
            state.side = Some(Side {
                session: Some(fork.clone()),
                text: String::new(),
            });
        }
        shared.on_update(says("fork", "in time"));
        let side = shared.core.state().retire_fork(&fork).unwrap();
        assert_eq!(side.text, "in time");
        shared.on_update(says("fork", "late"));
        shared.on_update(says("stranger", "never ours"));
        let entries = || session.with_thread(|thread| thread.entries(&Lane::Main).len());
        assert_eq!(entries(), 0);
        shared.on_update(says("main", "ours"));
        assert_eq!(entries(), 1);
    }
}
