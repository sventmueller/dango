//! The user's messages on their way to Codex: each starts a turn or goes into the one that runs (`turn/steer`). One
//! Codex refuses to take into a turn, as a review or a compaction takes none and a turn may end just then, goes out
//! again as soon as it can.

use super::*;

/// A message on its way to Codex.
pub(super) struct Outgoing {
    message: UserMessage,
    /// Its `input` items, read once, as the running turn may change an attached file before it goes out again.
    input: Vec<Value>,
    /// The key the thread shows it under, once it does.
    shown: Option<String>,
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
        let (running, starting) = {
            let state = self.shared.core.state();
            (state.mapper.turn().map(str::to_string), state.starting)
        };
        match running {
            Some(_) if schema.is_some() => Err(SessionError::Busy),
            Some(turn) => (self.shared)
                .steer(&thread, turn, self.shared.outgoing(message))
                .map(Some),
            None if starting => Err(SessionError::Busy),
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
        let (params, overrides, updates, key) = {
            let mut state = self.core.state();
            if state.starting || state.mapper.turn().is_some() {
                return Err(SessionError::Busy);
            }
            let mut updates = Vec::new();
            if state.thread.title().is_empty() {
                let title = ide_thread::title_from(&message.text);
                if !title.is_empty() {
                    updates.push(Update::Title(title));
                }
            }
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
            state.starting = true;
            (params, overrides, updates, key)
        };
        self.core.apply(updates);
        let after: After = Box::new(move |result, shared| {
            shared.turn_answered(result, overrides);
            shared.taken(&key);
        });
        self.call(method::TURN_START, params, Some(after), reply::unit)
            .submitted()
    }

    /// Takes in the answer to `turn/start`, which went out with `overrides`.
    fn turn_answered(self: &Arc<Self>, result: &Answer, overrides: Overrides) {
        let updates = {
            let mut state = self.core.state();
            state.starting = false;
            match result {
                Ok(result) => {
                    if let Some(turn) = result.get("turn").and_then(|t| text(t, "id")) {
                        state.mapper.turn_answered(turn);
                    }
                    Vec::new()
                }
                Err(error) => {
                    // A stop asked for while this turn was starting has nothing left to stop.
                    state.interrupt = false;
                    state.overrides.restore(overrides);
                    let (kind, message) = match error {
                        SessionError::Server(error) => (
                            error.data.as_ref().map_or(ErrorKind::Api, crate::mapping::error_kind),
                            error.message.clone(),
                        ),
                        error => (ErrorKind::Process, error.to_string()),
                    };
                    let mut updates = state.mapper.error(kind, message, SystemTime::now());
                    updates.extend(state.mapper.abandon(SystemTime::now()));
                    updates
                }
            }
        };
        self.core.apply(updates);
        if result.is_err() {
            self.send_refused();
        }
    }

    /// Message `key` waits for Codex no more; tells so, as nothing in the thread may change with it.
    fn taken(&self, key: &str) {
        let held = self.core.state().untaken.remove(key);
        if held {
            self.core.emit(Event::Changed(Vec::new()));
        }
    }

    /// Adds `outgoing` to `turn`; its key.
    fn steer(self: &Arc<Self>, thread: &str, turn: String, mut outgoing: Outgoing) -> Result<String, SessionError> {
        let (key, updates) = {
            let mut state = self.core.state();
            let (key, updates) = match outgoing.shown.take() {
                Some(key) => {
                    state.mapper.steered_shown(&key);
                    (key, Vec::new())
                }
                None => state.mapper.steered(&outgoing.message, SystemTime::now()),
            };
            state.untaken.insert(key.clone());
            (key, updates)
        };
        outgoing.shown = Some(key.clone());
        let mut params = json!({"threadId": thread});
        params["input"] = json!(outgoing.input);
        params["expectedTurnId"] = json!(turn);
        params["clientUserMessageId"] = json!(key);
        self.core.apply(updates);
        let sent = key.clone();
        let after: After = Box::new(move |result, shared| match result {
            Ok(_) => shared.taken(&sent),
            // Codex answers so only before it took the message, so sending it again cannot run it twice.
            Err(SessionError::Server(error)) if error.code == RpcError::INVALID_REQUEST => {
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
                let updates = (shared.core.state().mapper).error(ErrorKind::Turn, error.to_string(), SystemTime::now());
                shared.core.apply(updates);
                shared.taken(&sent);
            }
        });
        let submitted = (self.call(method::TURN_STEER, params, Some(after), reply::unit)).submitted();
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
                    None if state.starting => return,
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
