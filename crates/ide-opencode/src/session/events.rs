//! The event stream: `GET /api/event` as server-sent events, one `V2Event` per event. The server reports every
//! location's events on it, so the mapper keeps to the session's; permissions and forms become requests that wait
//! for the user, and changed agents or models are read anew.
//!
//! The stream is volatile by the schema's contract: events while it is down are missed. When it breaks while the
//! server runs, the session reports the gap and opens it again a few times before it gives up; `Session::resync`
//! catches up on what the gap swallowed.

use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;

use ide_thread::{Decision, RequestState, Status, Update};
use serde_json::Value;

use super::children::{self, Origin};
use super::payload::EventFields;
use super::{Event, ServerError, SessionError, Shared, lock};
use crate::OpenCodeError;
use crate::http::Events;
use crate::mapping::text;
use crate::requests::{self, Offer, Pick};

/// The events that end a session's turn, after which none of its requests waits.
const TURN_ENDS: [&str; 4] = [
    "session.execution.succeeded",
    "session.execution.failed",
    "session.execution.interrupted",
    "session.idle",
];

/// How often a broken stream is opened again.
const RECONNECTS: u32 = 5;

/// How long to wait before opening it again.
const RECONNECT_PAUSE: Duration = Duration::from_millis(300);

fn connect(shared: &Shared) -> Result<Events, SessionError> {
    match shared
        .endpoint()?
        .events("/api/event")
        .map_err(|error| SessionError::Own(OpenCodeError::Http(error)))?
    {
        Ok(events) => {
            if let Ok(closer) = events.closer() {
                *lock(&shared.stream) = Some(closer);
            }
            Ok(events)
        }
        Err(response) => Err(SessionError::Own(OpenCodeError::Server(ServerError::from_response(
            &response,
        )))),
    }
}

/// Opens the stream and reads it on a thread of its own until the session ends.
pub(super) fn subscribe(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let events = connect(shared)?;
    let reader = shared.clone();
    std::thread::Builder::new()
        .name("opencode-events".into())
        .spawn(move || {
            let ended = || {
                // Once the session ended, the thread that called `finish` tells the end.
                if !reader.core.is_ended() {
                    reader.end_after_panic();
                }
            };
            ide_core::panic::contain("opencode: reading the event stream", || read(&reader, events), ended);
        })
        .map(drop)
        .map_err(|e| SessionError::NotStarted(ide_agent_core::Cause::new(e)))
}

fn read(shared: &Arc<Shared>, mut events: Events) {
    let mut left = RECONNECTS;
    loop {
        while let Some(event) = events.next_event() {
            left = RECONNECTS;
            if let Ok(value) = serde_json::from_str::<Value>(&event.data) {
                on_event(shared, &value);
            }
        }
        if shared.core.is_ended() || shared.core.is_stopping() {
            return;
        }
        shared.core.emit(Event::StreamGap);
        let mut error = SessionError::Closed;
        let reopened = loop {
            if left == 0 {
                break None;
            }
            left -= 1;
            std::thread::sleep(RECONNECT_PAUSE);
            if shared.core.is_ended() || shared.core.is_stopping() {
                return;
            }
            match connect(shared) {
                Ok(events) => break Some(events),
                Err(e) => error = e,
            }
        };
        match reopened {
            Some(reopened) => {
                events = reopened;
                shared.core.emit(Event::StreamResumed);
            }
            None => {
                shared.core.fail(error);
                shared.core.set_stopping();
                shared.close();
                shared.core.stop(ide_agent_core::END_GRACE);
                return;
            }
        }
    }
}

fn ours(shared: &Shared, session: Option<&str>) -> bool {
    let own = shared.core.state().session_id.clone();
    session.is_some() && own.as_deref() == session
}

pub(super) fn on_event(shared: &Arc<Shared>, event: &Value) {
    let kind = text(event, "type").unwrap_or_default();
    // Borrowed, so that no event is copied before the mapper reads it.
    let data = event.get("data").unwrap_or(&Value::Null);
    let fields: EventFields = ide_agent_core::json::read(data);
    match kind {
        "permission.asked" => return asked(shared, data, false),
        "form.created" => return asked(shared, &fields.form, true),
        "permission.replied" => {
            let decision = match fields.reply.as_deref() {
                Some("once") => Pick::Once.decision(),
                Some("always") => Pick::Always.decision(),
                _ => Pick::Reject.decision(),
            };
            return settled(shared, fields.request_id.as_deref(), RequestState::Decided(decision));
        }
        "form.replied" => {
            return settled(
                shared,
                fields.id.as_deref(),
                RequestState::Decided(Decision::Answered(Vec::new())),
            );
        }
        "form.cancelled" => return settled(shared, fields.id.as_deref(), RequestState::Withdrawn),
        "mcp.status.changed" => {
            if let Some(server) = fields.server {
                shared.core.emit(Event::McpChanged(server));
            }
            return;
        }
        "agent.updated"
        | "model.updated"
        | "provider.updated"
        | "models-dev.refreshed"
        | "credential.updated"
        | "credential.switched"
        | "integration.updated"
        | "command.updated" => return refresh(shared),
        "session.inbox.enqueued" => enqueued(shared, &fields),
        "session.created" => children::created(shared, data),
        _ => {}
    }
    if kind.starts_with("session.execution.")
        && kind != "session.execution.started"
        && ours(shared, fields.session_id.as_deref())
    {
        shared.core.state().command = None;
    }
    let (updates, learned) = {
        let mut state = shared.core.state();
        let super::State { mapper, caps, .. } = &mut *state;
        mapper.event(event, caps, SystemTime::now())
    };
    shared.core.apply(updates);
    if TURN_ENDS.contains(&kind) {
        orphans(shared, fields.session_id.as_deref());
    }
    if learned {
        shared.core.emit(Event::Capabilities);
    }
    if kind == "session.execution.started" && std::mem::take(&mut shared.core.state().interrupt) {
        shared.interrupt();
    }
}

/// A permission or form of the session or one of its subagents, which waits for the user from now on; one of a
/// session not known yet is asked about on a thread of its own, as the server's answer takes a moment.
fn asked(shared: &Arc<Shared>, data: &Value, form: bool) {
    let Some(session) = text(data, "sessionID") else {
        return;
    };
    match children::origin(shared, session) {
        Origin::Unknown => {
            let (shared, data, session) = (shared.clone(), data.clone(), session.to_string());
            let spawned = std::thread::Builder::new()
                .name("opencode-subagent".into())
                .spawn(move || {
                    let origin = children::learn(&shared, &session);
                    if origin != Origin::Unknown {
                        ask(&shared, &data, form, &origin);
                    }
                });
            drop(spawned);
        }
        origin => ask(shared, data, form, &origin),
    }
}

/// Shows the request `data` asked by `origin` and keeps its offer; one that waits already keeps the offer it has,
/// which may carry an answer on its way, and its entry is shown again, as after a rebuilt history.
pub(super) fn ask(shared: &Shared, data: &Value, form: bool, origin: &Origin) {
    let updates = {
        let mut state = shared.core.state();
        let made = if form {
            state.mapper.form(data, SystemTime::now())
        } else {
            state.mapper.permission(data, SystemTime::now())
        };
        let Some(mut made) = made else {
            return;
        };
        if let Origin::Child(session, name) = origin {
            requests::from_child(&mut made, session, name);
        }
        let (id, offer, updates) = made;
        state.asks.entry(id).or_insert(offer);
        updates
    };
    shared.core.apply(updates);
}

/// The turn of `session` ended: what it asked and no answer is on its way to no longer waits, and what the thread
/// only shows of the session's own turn is withdrawn.
fn orphans(shared: &Shared, session: Option<&str>) {
    let Some(session) = session else { return };
    let updates = {
        let mut state = shared.core.state();
        let own = state.session_id.as_deref() == Some(session);
        let ids: Vec<String> = (state.asks.iter())
            .filter(|(_, offer)| offer.sending.is_none())
            .filter(|(_, offer)| match &offer.session {
                Some(child) => child == session,
                None => own,
            })
            .map(|(id, _)| id.clone())
            .collect();
        let mut updates: Vec<Update> = (ids.iter())
            .filter_map(|id| state.asks.remove(id))
            .map(requests::withdrawn)
            .collect();
        if own {
            updates.push(Update::WithdrawPreviews { lane: None });
        }
        updates
    };
    shared.core.apply(updates);
}

/// A message entered the session's inbox: the first user message after a command is the one the command sent, whose
/// id rewinding takes, as a prompt's answer names it for a prompt.
fn enqueued(shared: &Shared, data: &EventFields) {
    if !ours(shared, data.session_id.as_deref()) || data.item.kind.as_deref() != Some("user") {
        return;
    }
    let Some(id) = data.inbox_id.as_deref() else { return };
    let Some(key) = shared.core.state().command.take() else {
        return;
    };
    shared.core.apply(vec![crate::mapping::chain(key, id)]);
}

/// A request that was answered or withdrawn elsewhere, such as by OpenCode when its turn ended.
fn settled(shared: &Shared, id: Option<&str>, outcome: RequestState) {
    let updates = {
        let mut state = shared.core.state();
        let Some(mut offer) = id.and_then(|id| state.asks.remove(id)) else {
            return;
        };
        let mut updates = match settled_as(&mut offer, outcome) {
            RequestState::Decided(decision) => requests::decided(&offer, decision, false),
            _ => vec![requests::withdrawn(offer)],
        };
        // A turn that ended set the status already; only one that waited goes on.
        if state.asks.is_empty() && state.thread.status() == Status::RequiresAction {
            updates.push(Update::Status(Status::Running));
        }
        updates
    };
    shared.core.apply(updates);
}

/// What a request the server settled reads as: the user's answer when this session sent one, as the stream may tell
/// it before the answer's response comes; a rejection nobody here sent is OpenCode's own as it stopped the turn, so
/// the request was withdrawn, not refused by the user.
fn settled_as(offer: &mut Offer, outcome: RequestState) -> RequestState {
    match (offer.sending.take(), outcome) {
        (Some(ours), _) => RequestState::Decided(ours),
        (None, RequestState::Decided(Decision::Denied { .. })) => RequestState::Withdrawn,
        (None, other) => other,
    }
}

/// Reads the agents, models and providers anew after the server said they changed.
fn refresh(shared: &Arc<Shared>) {
    let again = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("opencode-refresh".into())
        .spawn(move || {
            if super::open::learn_offers(&again).is_ok() {
                again.core.emit(Event::Capabilities);
            }
        });
    if let Err(error) = spawned {
        shared
            .core
            .fail(SessionError::NotStarted(ide_agent_core::Cause::new(error)));
    }
}
