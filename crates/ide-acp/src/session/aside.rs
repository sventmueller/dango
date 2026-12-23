//! A question beside the conversation (E146, `docs/acp.md`), asked in a fork of the session whose output the main
//! thread never sees and whose tool calls are refused.

use std::time::Duration;

use agent_client_protocol::v1::schema as acp;

use super::{AcpError, SETTING, Session, SessionError, ask};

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
            Ok(forked) => {
                if let Some(side) = shared.core.state().side.as_mut() {
                    side.session = Some(forked.session_id.clone());
                }
                let prompt = acp::PromptRequest::new(
                    forked.session_id.clone(),
                    vec![acp::ContentBlock::Text(acp::TextContent::new(question))],
                );
                let Some(connection) = shared.connection() else {
                    shared.core.state().side = None;
                    return done(Err(SessionError::Closed));
                };
                let close = shared.core.state().caps.close;
                let closing = connection.clone();
                ask(&connection, prompt, Some(ASIDE), move |result| {
                    let side = shared.core.state().side.take_if(|side| side.is(&forked.session_id));
                    if close {
                        ask(
                            &closing,
                            acp::CloseSessionRequest::new(forked.session_id),
                            Some(SETTING),
                            |_| {},
                        );
                    }
                    let text = side.map(|side| side.text).unwrap_or_default();
                    done(
                        result
                            .map(|_| text)
                            .map_err(|e| SessionError::Own(AcpError::Agent(e.message))),
                    );
                });
            }
            Err(error) => {
                shared.core.state().side = None;
                done(Err(SessionError::Own(AcpError::Agent(error.message))));
            }
        });
        Ok(())
    }
}
