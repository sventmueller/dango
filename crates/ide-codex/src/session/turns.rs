//! The user's messages on their way to Codex: each starts a turn or goes into the one that runs (`turn/steer`). One
//! Codex refuses to take into a turn, as a review or a compaction takes none and a turn may end just then, goes out
//! again as soon as it can.

use ide_agent_core::acceptance::unclear_words;
use ide_agent_core::mapping::title_from_prompt;
use ide_core::explain::Explain;

use super::*;
use crate::CodexError;

/// A message on its way to Codex.
pub(super) struct Outgoing {
    message: UserMessage,
    /// Its `input` items, read once, as the running turn may change an attached file before it goes out again.
    input: Vec<Value>,
    /// The key the thread shows it under, once it does.
    pub(super) shown: Option<String>,
}

/// How a message goes to Codex.
enum Next {
    Start,
    Steer(String),
}

impl Session {
    /// Sends `message`: it starts a turn, or while one runs, is added to it (`turn/steer`).
    pub fn send(&self, message: UserMessage) -> Result<(), SessionError> {
        self.send_turn(message, None).map(drop)
    }

    /// Starts a turn whose final answer follows the JSON schema `schema` (`outputSchema` of `turn/start`, C63);
    /// while a turn runs it is `Busy`, as steering takes no schema.
    pub fn send_with_schema(&self, message: UserMessage, schema: Value) -> Result<(), SessionError> {
        self.send_turn(message, Some(schema)).map(drop)
    }

    /// Sends `message`; the key of one that went into the running turn, which Codex may still refuse.
    pub(super) fn send_turn(
        &self,
        message: UserMessage,
        schema: Option<Value>,
    ) -> Result<Option<String>, SessionError> {
        let thread = self.thread_id()?;
        let (running, idle) = {
            let state = self.shared.core.state();
            (
                state.mapper.turn().map(str::to_string),
                state.mapper.turn_state().is_idle(),
            )
        };
        match running {
            Some(_) if schema.is_some() => Err(SessionError::Busy),
            Some(turn) => (self.shared)
                .steer(&thread, turn, self.shared.outgoing(message))
                .map(Some),
            None if !idle => Err(SessionError::Busy),
            None => (self.shared)
                .start_turn(&thread, &self.shared.outgoing(message), schema)
                .map(|()| None),
        }
    }
}

impl Shared {
    /// `message` with its `input`, built without the state's lock, as it reads files and encodes images.
    fn outgoing(&self, message: UserMessage) -> Outgoing {
        let images = self.core.state().caps.images();
        let input = crate::prompt::input(&message, images, &self.launch);
        Outgoing {
            message,
            input,
            shown: None,
        }
    }

    /// Starts a turn with `outgoing`.
    fn start_turn(
        self: &Arc<Self>,
        thread: &str,
        outgoing: &Outgoing,
        schema: Option<Value>,
    ) -> Result<(), SessionError> {
        let Outgoing { message, input, shown } = outgoing;
        let (params, overrides, key) = self.core.try_change(|state| {
            if !state.mapper.turn_state().is_idle() {
                return Err(SessionError::Busy);
            }
            let mut updates: Vec<Update> = title_from_prompt(&state.thread, message).into_iter().collect();
            let (key, begun) = match shown {
                Some(key) => {
                    let begun = state.mapper.begin_shown(key, SystemTime::now());
                    (key.clone(), begun)
                }
                None => state.mapper.begin_turn(message, SystemTime::now()),
            };
            updates.extend(begun);
            let overrides = std::mem::take(&mut state.overrides);
            let mut params = json!({"threadId": thread});
            params["input"] = json!(input);
            params["clientUserMessageId"] = json!(key);
            overrides.write(&mut params, state.caps.model.as_deref(), state.caps.effort.as_deref());
            #[cfg(feature = "orders")]
            if let Some(bounds) = &self.launch.confinement {
                bounds.bound_turn(&mut params);
            }
            if let Some(schema) = schema {
                params["outputSchema"] = schema;
            }
            state.prompts.hand(&key);
            Ok((updates, (params, overrides, key)))
        })?;
        let after: After = Box::new(move |result, shared| shared.turn_answered(&key, result, overrides));
        self.submit(method::TURN_START, params, Some(after), reply::unit, REQUEST_TIMEOUT)
            .1
    }

    /// Takes in the answer to `turn/start` for message `key`, which went out with `overrides`.
    fn turn_answered(self: &Arc<Self>, key: &str, result: &Answer, overrides: Overrides) {
        let (idle, news) = self.core.change(|state| {
            // With what the thread shows of the turn's end, which would otherwise be taken for the sign.
            let news = state.settled(key, sign(result));
            let updates = match result {
                Ok(result) => {
                    if let Some(turn) = ide_agent_core::json::read::<crate::protocol::TurnAnswer>(result)
                        .turn
                        .id
                    {
                        state.mapper.turn_answered(key, &turn);
                    }
                    Vec::new()
                }
                // The turn began all the same, so it goes on, and only its answer is lost.
                Err(error) if !state.mapper.turn_refused(key) => {
                    ide_core::diag::report("codex: the answer to a turn that began", error);
                    Vec::new()
                }
                Err(error) => {
                    state.overrides.restore(overrides);
                    let (kind, message) = match error {
                        SessionError::Own(CodexError::Server(error)) => (
                            error.data.as_ref().map_or(ErrorKind::Api, crate::mapping::error_kind),
                            error.message.clone(),
                        ),
                        error => (ErrorKind::Process, unsettled(error)),
                    };
                    let mut updates = state.mapper.error(kind, message, SystemTime::now());
                    updates.extend(state.mapper.abandon(SystemTime::now()));
                    updates
                }
            };
            (updates, (state.mapper.turn_state().is_idle(), news))
        });
        if news {
            self.core.emit(Event::Changed(Vec::new()));
        }
        if idle {
            self.send_refused();
        }
    }

    /// Message `key` waits for Codex no more, as `found` says; tells so, as nothing in the thread may change with it.
    pub(super) fn settled(&self, key: &str, found: Acceptance) {
        let news = self.core.state().settled(key, found);
        if news {
            self.core.emit(Event::Changed(Vec::new()));
        }
    }

    /// Adds `outgoing` to `turn`; its key.
    fn steer(self: &Arc<Self>, thread: &str, turn: String, mut outgoing: Outgoing) -> Result<String, SessionError> {
        let key = self.core.change(|state| {
            let (key, updates) = match outgoing.shown.take() {
                Some(key) => {
                    state.mapper.steered_shown(&key);
                    (key, Vec::new())
                }
                None => state.mapper.steered(&outgoing.message, SystemTime::now()),
            };
            state.untaken.insert(key.clone());
            state.prompts.hand(&key);
            (updates, key)
        });
        outgoing.shown = Some(key.clone());
        let mut params = json!({"threadId": thread});
        params["input"] = json!(outgoing.input);
        params["expectedTurnId"] = json!(turn);
        params["clientUserMessageId"] = json!(key);
        let sent = key.clone();
        let after: After = Box::new(move |result, shared| match result {
            Ok(_) => shared.settled(&sent, Acceptance::Taken),
            // Codex answers so only before it took the message, so sending it again cannot run it twice.
            Err(SessionError::Own(CodexError::Server(error))) if error.code == RpcError::INVALID_REQUEST => {
                let moved_on = {
                    let mut state = shared.core.state();
                    state.refused.push_back(outgoing);
                    state.mapper.turn() != Some(turn.as_str())
                };
                if moved_on {
                    shared.send_refused();
                }
            }
            Err(error) => {
                let news = shared.core.change(|state| {
                    let news = state.settled(&sent, sign(result));
                    let words = unsettled(error);
                    (state.mapper.error(ErrorKind::Turn, words, SystemTime::now()), news)
                });
                if news {
                    shared.core.emit(Event::Changed(Vec::new()));
                }
            }
        });
        let (_, submitted) = self.submit(method::TURN_STEER, params, Some(after), reply::unit, REQUEST_TIMEOUT);
        if submitted.is_err() {
            self.core.state().untaken.remove(&key);
        }
        submitted.map(|()| key)
    }

    /// Sends the messages Codex refused, in their order: into the turn that runs now, or the first as a new turn,
    /// whose start sends the others.
    pub(super) fn send_refused(self: &Arc<Self>) {
        loop {
            let (thread, next, outgoing) = {
                let mut state = self.core.state();
                let next = match state.mapper.turn() {
                    Some(turn) => Next::Steer(turn.to_string()),
                    None if !state.mapper.turn_state().is_idle() => return,
                    None => Next::Start,
                };
                let Some(thread) = state.thread_id.clone() else { return };
                let Some(outgoing) = state.refused.pop_front() else {
                    return;
                };
                (thread, next, outgoing)
            };
            match next {
                // A refusal of the request itself reaches the thread through its answer.
                Next::Steer(turn) => drop(self.steer(&thread, turn, outgoing)),
                Next::Start => {
                    let sent = self.start_turn(&thread, &outgoing, None);
                    if sent == Err(SessionError::Busy) {
                        self.core.state().refused.push_front(outgoing);
                    }
                    return;
                }
            }
        }
    }
}

/// What the answer `result` to a message says of it (E477): only an answer of Codex settles it, while one that did not
/// come in time or cannot be read leaves open whether Codex took it; one that was never written can go again.
fn sign(result: &Answer) -> Acceptance {
    match result {
        Ok(_) => Acceptance::Taken,
        Err(SessionError::Own(CodexError::Server(_))) => Acceptance::Refused,
        Err(SessionError::Closed | SessionError::Own(CodexError::Congested)) => Acceptance::Absent,
        Err(_) => Acceptance::Unclear,
    }
}

/// The words for a message Codex did not take as `error` says.
fn unsettled(error: &SessionError) -> String {
    match sign(&Err(error.clone())) {
        Acceptance::Unclear => format!("{} ({})", unclear_words(), error.explain()),
        _ => error.explain(),
    }
}
