//! Opening the conversation: the handshake, then `session/load` or `session/new`. Until the agent answered, the
//! conversation takes no prompt, while what the agent replays of one it loads fills the thread already.

use std::time::{Duration, SystemTime};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::{Agent, ConnectionTo};
use ide_thread::{Status, Update};

use super::{AcpError, Event, SETTING, SessionError, Shared, State, handover, within};
use crate::capabilities::Learn;
use crate::launch::mode_name;

/// How long the agent may take to answer `initialize`.
const INITIALIZE: Duration = Duration::from_secs(60);

/// How long the agent may take to open a session; loading one replays the whole conversation, so it gets longer.
const NEW_SESSION: Duration = Duration::from_secs(60);
const LOAD_SESSION: Duration = Duration::from_secs(180);

pub(super) async fn initialize(shared: &Shared, connection: &ConnectionTo<Agent>) -> Result<(), SessionError> {
    let request = acp::InitializeRequest::new(ProtocolVersion::V1).client_info(acp::Implementation::new(
        &ide_core::identity::identity().name,
        &ide_core::identity::identity().version,
    ));
    let response = within(INITIALIZE, connection.send_request(request).block_task())
        .await
        .ok_or(SessionError::Own(AcpError::Timeout("initialize")))?
        .map_err(|e| SessionError::Own(AcpError::Agent(e.message)))?;
    let version = response.protocol_version.as_u16();
    shared.core.state().caps.learn_initialize(&response);
    shared.core.emit(Event::Capabilities);
    if version != ProtocolVersion::V1.as_u16() {
        return Err(SessionError::Own(AcpError::Version(version)));
    }
    Ok(())
}

/// The session the agent opened, with its modes and options.
pub(super) type Opened = (
    acp::SessionId,
    Option<acp::SessionModeState>,
    Option<Vec<acp::SessionConfigOption>>,
);

impl State {
    /// Begins to open a conversation, the one `load` names or a new one; false where one is being opened already or a
    /// turn is on its way in the one that is open. The agent replays the whole conversation while it loads, so what
    /// the thread showed goes once the agent has it ([`State::makes_room`]).
    pub(super) fn begin_opening(&mut self, load: Option<&acp::SessionId>) -> (Vec<Update>, bool) {
        if !self.mapper.turn.is_idle() || !self.conversation.begin(load.cloned()) {
            return (Vec::new(), false);
        }
        // Before the cards go, as a request that waits without one could never be answered.
        let mut updates = self.withdraw_asks();
        updates.extend(self.mapper.settle(SystemTime::now()));
        self.replaced = load.is_some();
        (updates, true)
    }

    /// The agent has the conversation it loads, so what the thread showed before makes room for it.
    pub(super) fn makes_room(&mut self) -> Option<Update> {
        std::mem::take(&mut self.replaced).then_some(Update::Clear)
    }

    /// The agent did not open the conversation, so none takes prompts.
    pub(super) fn fail_opening(&mut self) -> Vec<Update> {
        self.conversation.close();
        self.replaced = false;
        let mut updates = self.withdraw_asks();
        updates.extend(self.mapper.settle(SystemTime::now()));
        updates.push(Update::Status(Status::Idle));
        updates
    }

    /// The conversation is open as the agent answered and takes prompts.
    pub(super) fn finish_opening(&mut self, (session, modes, options): Opened) -> Vec<Update> {
        let room = self.makes_room();
        let State { mapper, caps, .. } = self;
        caps.learn_modes(modes.as_ref());
        caps.learn_options(options.as_deref().unwrap_or_default());
        let mut updates: Vec<Update> = room.into_iter().chain(mapper.settle(SystemTime::now())).collect();
        updates.push(Update::Session(session.0.to_string()));
        if let Some(mode) = &caps.mode {
            updates.push(Update::Mode(mode.clone()));
        }
        updates.extend(mapper.options_changed(caps));
        if self.asks.is_empty() {
            updates.push(Update::Status(Status::Idle));
        }
        self.conversation.opened(session);
        updates
    }
}

/// Puts the opened session into the first of the modes `wanted` its agent offers, before any prompt.
async fn choose_mode(
    connection: &ConnectionTo<Agent>,
    (session, modes, options): &mut Opened,
    wanted: &[String],
) -> Result<(), SessionError> {
    let Some(modes) = modes else { return Ok(()) };
    let offered = |name: &String| {
        let offers = modes.available_modes.iter().map(|mode| &mode.id);
        offers.into_iter().find(|id| mode_name(&id.0) == name).cloned()
    };
    let Some(mode) = wanted.iter().find_map(offered) else {
        return Ok(());
    };
    if modes.current_mode_id != mode {
        let request = acp::SetSessionModeRequest::new(session.clone(), mode.clone());
        within(SETTING, connection.send_request(request).block_task())
            .await
            .ok_or(SessionError::Own(AcpError::Timeout("session/set_mode")))?
            .map_err(|e| SessionError::Own(AcpError::Agent(e.message)))?;
        // An agent may name its mode among its options too, which its answer before the change still has.
        for option in options.iter_mut().flatten() {
            if let (Some(acp::SessionConfigOptionCategory::Mode), acp::SessionConfigKind::Select(select)) =
                (&option.category, &mut option.kind)
            {
                select.current_value = acp::SessionConfigValueId::new(mode.0.clone());
            }
        }
        modes.current_mode_id = mode;
    }
    Ok(())
}

/// Opens the conversation: loads the one to continue where the agent can, else starts a new one.
pub(super) async fn open(shared: &Shared, connection: &ConnectionTo<Agent>) -> Result<(), SessionError> {
    let launch = &shared.launch;
    let meta = launch.session_meta.as_ref().and_then(|m| m.as_object().cloned());
    let (load, servers) = {
        let state = shared.core.state();
        let servers = handover::handover(launch.handed_servers(), &state.caps, &launch.env, &launch.cwd);
        let load = (launch.resume.clone()).filter(|_| state.caps.load_session);
        (load.map(acp::SessionId::new), servers)
    };
    if !shared.core.change(|state| state.begin_opening(load.as_ref())) {
        return Ok(());
    }
    let answer = match load {
        Some(session) => {
            let request = acp::LoadSessionRequest::new(session.clone(), launch.folder())
                .mcp_servers(servers)
                .meta(meta);
            within(LOAD_SESSION, connection.send_request(request).block_task())
                .await
                .map(|answer| answer.map(|r| (session, r.modes, r.config_options)))
                .ok_or("session/load")
        }
        None => {
            let request = acp::NewSessionRequest::new(launch.folder())
                .mcp_servers(servers)
                .meta(meta);
            within(NEW_SESSION, connection.send_request(request).block_task())
                .await
                .map(|answer| answer.map(|r| (r.session_id, r.modes, r.config_options)))
                .ok_or("session/new")
        }
    };
    let failed = match answer {
        Ok(Ok(mut opened)) => {
            if let Err(error) = choose_mode(connection, &mut opened, &launch.modes).await {
                shared.core.update(State::fail_opening);
                return Err(error);
            }
            shared.core.update(|state| state.finish_opening(opened));
            shared.core.emit(Event::Capabilities);
            return Ok(());
        }
        Ok(Err(error)) if error.code == acp::ErrorCode::AuthRequired => SessionError::SignIn(None),
        Ok(Err(error)) => SessionError::Own(AcpError::Agent(error.message)),
        Err(method) => SessionError::Own(AcpError::Timeout(method)),
    };
    shared.core.update(State::fail_opening);
    Err(failed)
}

#[cfg(test)]
mod tests {
    use ide_agent_core::AgentSession;
    use ide_thread::{EntryKind, Lane, UserMessage};

    use super::super::stub::{says, silent};
    use super::*;

    fn texts(session: &super::super::Session) -> Vec<String> {
        session.with_thread(|thread| {
            let entries = thread.entries(&Lane::Main).iter();
            entries
                .filter_map(|entry| match &entry.kind {
                    EntryKind::UserMessage(m) => Some(format!("user {}", m.text)),
                    EntryKind::AgentMessage(m) => Some(format!("agent {}", m.markdown)),
                    _ => None,
                })
                .collect()
        })
    }

    #[test]
    fn a_conversation_takes_no_prompt_while_the_agent_still_replays_it() {
        let (session, _supervisor, _dir) = silent("acp-load");
        let shared = &session.shared;
        let id = acp::SessionId::new("earlier");
        assert!(shared.core.change(|state| state.begin_opening(Some(&id))));
        assert!(!session.is_ready());
        assert_eq!(shared.core.state().open_session(), Err(SessionError::Busy));
        let asked = acp::ContentChunk::new(acp::ContentBlock::from("question"));
        let asked = acp::SessionUpdate::UserMessageChunk(asked);
        shared.on_update(acp::SessionNotification::new("earlier", asked));
        shared.on_update(says("earlier", "answer"));
        assert_eq!(texts(&session), ["user question", "agent answer"]);
        shared
            .core
            .update(|state| state.finish_opening((id.clone(), None, None)));
        assert!(session.is_ready());
        assert_eq!(shared.core.state().open_session(), Ok(id));
    }

    #[test]
    fn a_conversation_with_a_turn_on_its_way_is_not_opened_again() {
        let (session, _supervisor, _dir) = silent("acp-reopen");
        let shared = &session.shared;
        let id = acp::SessionId::new("s");
        shared
            .core
            .update(|state| state.finish_opening((id.clone(), None, None)));
        let begun = shared.core.change(|state| {
            let (_, updates) = state
                .mapper
                .begin_turn(&UserMessage::default(), SystemTime::now())
                .unwrap();
            (updates, state.begin_opening(Some(&id)).1)
        });
        assert!(!begun);
        assert!(session.is_ready());
        assert_eq!(session.with_thread(ide_thread::Thread::status), Status::Running);
    }

    #[test]
    fn a_conversation_the_agent_cannot_load_stays_on_the_screen() {
        let (session, _supervisor, _dir) = silent("acp-load-fails");
        let shared = &session.shared;
        let id = acp::SessionId::new("earlier");
        shared
            .core
            .update(|state| state.finish_opening((id.clone(), None, None)));
        shared.on_update(says("earlier", "answer"));
        assert_eq!(texts(&session), ["agent answer"]);
        assert!(shared.core.change(|state| state.begin_opening(Some(&id))));
        shared.core.update(State::fail_opening);
        assert_eq!(texts(&session), ["agent answer"]);
    }

    #[test]
    fn a_conversation_the_agent_loads_again_replaces_what_the_thread_showed() {
        let (session, _supervisor, _dir) = silent("acp-load-again");
        let shared = &session.shared;
        let id = acp::SessionId::new("earlier");
        shared
            .core
            .update(|state| state.finish_opening((id.clone(), None, None)));
        shared.on_update(says("earlier", "answer"));
        assert!(shared.core.change(|state| state.begin_opening(Some(&id))));
        shared.on_update(says("earlier", "answer"));
        shared.on_update(says("earlier", ", whole"));
        assert_eq!(texts(&session), ["agent answer, whole"]);
        let reload = |state: &mut State| {
            assert!(state.begin_opening(Some(&id)).1);
            state.finish_opening((id.clone(), None, None))
        };
        shared.core.update(State::fail_opening);
        shared.core.update(reload);
        assert!(texts(&session).is_empty(), "the agent has nothing to replay");
    }
}
