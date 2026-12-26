//! Applying a user message only after the writer has accepted it.

use std::sync::Arc;
use std::time::SystemTime;

use ide_agent_core::{Acceptance, Prompts};
use ide_thread::{Lane, Thread, Update, UserMessage};

use crate::mapping::Mapper;
use crate::protocol::Message;

use super::{Capabilities, Launch, RemoteControl, SessionError, State};

/// The mapper for a session `launch` starts, which goes on with the conversation of `thread` where it resumes one.
fn mapper_for(launch: &Launch, thread: &Thread) -> Mapper {
    let mut mapper = Mapper::new();
    if launch.resume.is_some() {
        mapper.resuming(chain_of(thread, launch.resume_at.as_deref()));
    }
    mapper
}

/// The frames of `thread`'s main conversation, up to `last` where the session resumes there.
fn chain_of(thread: &Thread, last: Option<&str>) -> Vec<String> {
    let mut chain: Vec<String> = (thread.entries(&Lane::Main).iter())
        .filter_map(|entry| entry.uuid.clone())
        .collect();
    if let Some(last) = last {
        chain.truncate(chain.iter().rposition(|frame| frame == last).unwrap_or(0));
        chain.push(last.to_owned());
    }
    chain
}

impl State {
    pub(super) fn new(launch: &Launch, thread: Thread) -> Self {
        Self {
            mapper: mapper_for(launch, &thread),
            thread: Arc::new(thread),
            capabilities: Capabilities::default(),
            context_refused: false,
            remote: RemoteControl::Unavailable,
            remote_chosen: None,
            remote_epoch: None,
            remote_url: None,
            remote_asked: 0,
            prompts: Prompts::default(),
        }
    }

    /// The state lock also keeps a fast reply from reaching the mapper before its prompt.
    pub(super) fn submit(
        &mut self,
        message: UserMessage,
        uuid: &str,
        enqueue: impl FnOnce() -> Result<(), SessionError>,
    ) -> Result<Vec<Update>, SessionError> {
        enqueue()?;
        self.prompts.hand(uuid);
        let mut updates: Vec<_> = message
            .waiting_key()
            .map(|key| Update::Remove { key })
            .into_iter()
            .collect();
        updates.extend(ide_agent_core::mapping::title_from_prompt(&self.thread, &message));
        updates.extend(self.mapper.user_message(message, uuid, SystemTime::now()));
        Ok(updates)
    }

    /// Whether `frame` shows that the CLI took a prompt not known as taken yet: it names the prompt's id as begun, or
    /// echoes the prompt, which releases without that frame do. One only `queued` is lost with the process.
    pub(super) fn shows(&mut self, frame: &Message) -> bool {
        let uuid = match frame {
            Message::User(user) if user.is_replay == Some(true) => user.uuid.as_deref(),
            Message::Unknown(frame) if text(frame, "type") == Some("command_lifecycle") => {
                (text(frame, "command_uuid")).filter(|_| text(frame, "state").is_some_and(|state| state != "queued"))
            }
            _ => None,
        };
        uuid.is_some_and(|uuid| self.prompts.settle(uuid, Acceptance::Taken))
    }
}

fn text<'a>(frame: &'a serde_json::Value, field: &str) -> Option<&'a str> {
    frame.get(field).and_then(serde_json::Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{Lane, Status, ThreadId};

    /// Whether `message` went out as `uuid`, with what the thread shows of it applied as the session does.
    fn went_out(state: &mut State, message: UserMessage, uuid: &str, written: Result<(), SessionError>) -> bool {
        let submitted = state.submit(message, uuid, || written);
        let went = submitted.is_ok();
        Arc::make_mut(&mut state.thread).apply_all(submitted.unwrap_or_default());
        went
    }

    #[test]
    fn a_refused_line_leaves_the_model_idle_and_can_be_retried() {
        let launch = Launch::new("/bin/false", Vec::new(), "/tmp");
        let thread = Thread::new(ThreadId::from("queue-test"), crate::AGENT, "/tmp");
        let mut state = State::new(&launch, thread);
        let message = UserMessage {
            text: "a prompt".into(),
            ..UserMessage::default()
        };

        for error in [SessionError::Own(crate::ClaudeError::Congested), SessionError::Closed] {
            assert!(!went_out(&mut state, message.clone(), "refused", Err(error)));
            assert_eq!(state.thread.status(), Status::Idle);
            assert!(state.thread.title().is_empty());
            assert!(state.thread.entries(&Lane::Main).is_empty());
            assert_eq!(state.mapper.prompts(), 0);
        }

        assert!(state.prompts.newest().is_none(), "a refused one was never handed over");
        assert!(went_out(&mut state, message, "accepted", Ok(())));
        assert_eq!(state.thread.status(), Status::Running);
        assert_eq!(state.thread.entries(&Lane::Main).len(), 1);
        assert_eq!(state.mapper.prompts(), 1);
    }

    #[test]
    fn a_prompt_is_taken_once_the_recorded_cli_says_it_began_or_echoes_it() {
        let launch = Launch::new("/bin/false", Vec::new(), "/tmp");
        let mut state = State::new(&launch, Thread::new(ThreadId::from("signs"), crate::AGENT, "/tmp"));
        let recorded = include_str!("../../tests/fixtures/recorded_interrupted_tools.ndjson");
        let first = "58e2d9fd-22a5-4b1e-b100-ba5dbde7a298";
        let message = UserMessage::default();
        assert!(went_out(&mut state, message.clone(), first, Ok(())));
        let mut states = Vec::new();
        for line in recorded.lines().filter(|line| line.starts_with('{')) {
            let Ok(frame) = crate::protocol::parse(line) else {
                continue;
            };
            let showed = state.shows(&frame);
            if let Message::Unknown(frame) = &frame
                && text(frame, "command_uuid") == Some(first)
            {
                states.push((text(frame, "state").unwrap_or_default().to_owned(), showed));
            }
        }
        assert_eq!(
            states,
            [
                ("queued".to_owned(), false),
                ("started".to_owned(), true),
                ("cancelled".to_owned(), false)
            ]
        );
        assert_eq!(state.prompts.get(first), Acceptance::Taken);

        assert!(went_out(&mut state, message, "echoed", Ok(())));
        let echo = r#"{"type":"user","uuid":"echoed","isReplay":true,"message":{"role":"user","content":"x"}}"#;
        assert!(crate::protocol::parse(echo).is_ok_and(|frame| state.shows(&frame)));
        assert!(
            crate::protocol::parse(echo).is_ok_and(|frame| !state.shows(&frame)),
            "told once"
        );
    }
}
