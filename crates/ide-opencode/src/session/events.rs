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

use ide_agent_core::asks::withdrawn;
use ide_core::explain::Explain;
use ide_thread::{Decision, ErrorKind, RequestState, Status, Update};
use serde_json::Value;
use splat_i18n::tf;

use super::children::{self, Origin};
use super::open::Waiting;
use super::payload::EventFields;
use super::{Event, ServerError, SessionError, Shared, lock};
use crate::OpenCodeError;
use crate::http::Events;
use crate::mapping::text;
use crate::requests::{self, Offer, Pick};

/// The events that end a session's turn, after which none of its requests waits.
pub(super) const TURN_ENDS: [&str; 4] = [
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
            // Without it nothing could end the thread that reads the stream.
            let closer = events
                .closer()
                .map_err(|error| SessionError::Own(OpenCodeError::Http(error.into())))?;
            *lock(&shared.stream) = Some(closer);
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
        let ended = loop {
            let event = match events.next_event() {
                Ok(event) => event,
                Err(ended) => break ended,
            };
            left = RECONNECTS;
            match serde_json::from_str::<Value>(&event.data) {
                Ok(value) => on_event(shared, &value),
                Err(error) => ide_core::diag::report("opencode: an event that does not parse", error),
            }
        };
        if shared.core.is_ended() || shared.core.is_stopping() {
            return;
        }
        ide_core::diag::report("opencode: the event stream broke off", &ended);
        shared.core.emit(Event::StreamGap);
        let mut error = SessionError::Own(OpenCodeError::Http(ended));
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
    let session = fields.session_id.as_deref();
    let (stop, learned) = shared.core.change(|state| {
        let own = session.is_some() && state.session_id.as_deref() == session;
        if own && kind.starts_with("session.execution.") && kind != "session.execution.started" {
            state.command = None;
        }
        let super::State { mapper, caps, .. } = state;
        let asked = mapper.turn.awaited().stop;
        let (mut updates, learned) = mapper.event(event, caps, SystemTime::now());
        let stop = asked && mapper.is_running();
        if let Some(mut reading) = state.reading.take() {
            reading.hear(kind, session, own, &updates, state);
            state.reading = Some(reading);
        }
        if TURN_ENDS.contains(&kind) {
            updates.extend(orphans(state, session));
        }
        (updates, (stop, learned))
    });
    if learned {
        shared.core.emit(Event::Capabilities);
    }
    if stop {
        shared.interrupt();
    }
}

/// A permission or form of the session or one of its subagents, which waits for the user from now on; one of a
/// session not known yet is asked about on a thread of its own, as the server's answer takes a moment.
fn asked(shared: &Arc<Shared>, data: &Value, form: bool) {
    let (Some(session), Some(id)) = (text(data, "sessionID"), text(data, "id")) else {
        return ide_core::diag::report("opencode: a request for the user", "it names no session or no id");
    };
    if let Some(origin) = children::origin(shared, session) {
        return ask(shared, &Waiting::new(data, form, Ok(origin)));
    }
    (shared.core.state().unplaced).insert(id.to_owned(), session.to_owned());
    let asking = (data.clone(), session.to_owned());
    ide_core::thread::detach_answering(
        "opencode-subagent",
        asking,
        {
            let shared = shared.clone();
            move |(data, session)| {
                let origin = children::place(&shared, &session, &children::AGAIN);
                placed(&shared, &Waiting::new(&data, form, origin));
            }
        },
        |(data, _), error| {
            let error = SessionError::NotStarted(ide_agent_core::Cause::new(error));
            placed(shared, &Waiting::new(&data, form, Err(error)));
        },
    );
}

/// Shows the request `asked`, unless it was settled while its session was asked for.
pub(super) fn placed(shared: &Shared, asked: &Waiting) {
    shared.core.update(|state| {
        let waits = asked.id().is_some_and(|id| state.unplaced.remove(id).is_some());
        if waits { show(state, asked) } else { Vec::new() }
    });
}

fn ask(shared: &Shared, asked: &Waiting) {
    shared.core.update(|state| show(state, asked));
}

/// What shows the request `asked` and keeps its offer; one that waits already keeps the offer it has, which may carry
/// an answer on its way, and its entry is shown again, as after a rebuilt history. One nobody could say the session of
/// is shown by that session's id, with the reason.
pub(super) fn show(state: &mut super::State, asked: &Waiting) -> Vec<Update> {
    let now = SystemTime::now();
    let made = match (&asked.origin, asked.form) {
        (Ok(Origin::Foreign), _) => None,
        (_, true) => state.mapper.form(&asked.data, now),
        (_, false) => state.mapper.permission(&asked.data, now),
    };
    let Some(mut made) = made else {
        return Vec::new();
    };
    let mut failed = Vec::new();
    match &asked.origin {
        Ok(Origin::Child(session, name)) => requests::from_child(&mut made, session, name),
        Ok(Origin::Own | Origin::Foreign) => {}
        Err(error) => {
            requests::from_child(&mut made, asked.session(), asked.session());
            let words = tf(
                "Zu welchem Subagenten eine Rückfrage gehört, ließ sich nicht feststellen. ({})",
                &[&error.explain()],
            );
            failed = state.mapper.error(ErrorKind::Other, words, now);
        }
    }
    let (id, offer, updates) = made;
    state.unplaced.remove(&id);
    state.asks.keep(id, offer);
    failed.into_iter().chain(updates).collect()
}

/// The turn of `session` ended: what it asked and no answer is on its way to no longer waits, and what the thread
/// only shows of the session's own turn is withdrawn.
fn orphans(state: &mut super::State, session: Option<&str>) -> Vec<Update> {
    let Some(session) = session else {
        return Vec::new();
    };
    let own = state.session_id.as_deref() == Some(session);
    state.unplaced.retain(|_, asking| asking != session);
    let mut updates = (state.asks).withdraw(|offer| {
        let of_session = offer.session.as_deref().map_or(own, |child| child == session);
        offer.sending.is_none() && of_session
    });
    if own {
        updates.push(Update::WithdrawPreviews { lane: None });
    }
    if own && !state.asks.is_empty() {
        updates.push(Update::Status(Status::RequiresAction));
    }
    updates.extend(state.goes_on());
    updates
}

/// A message entered the session's inbox: the first user message after a command is the one the command sent, whose
/// id rewinding takes, as a prompt's answer names it for a prompt.
fn enqueued(shared: &Shared, data: &EventFields) {
    if !ours(shared, data.session_id.as_deref()) || data.item.kind.as_deref() != Some("user") {
        return;
    }
    let Some(id) = data.inbox_id.as_deref() else { return };
    (shared.core).update(|state| {
        let command = state.command.take();
        command.map(|key| crate::mapping::chain(key, id)).into_iter().collect()
    });
}

/// A request that was answered or withdrawn elsewhere, such as by OpenCode when its turn ended.
fn settled(shared: &Shared, id: Option<&str>, outcome: RequestState) {
    let Some(id) = id else { return };
    shared.core.update(|state| {
        state.unplaced.remove(id);
        if let Some(reading) = &mut state.reading {
            reading.settle(id);
        }
        let Some(mut offer) = state.asks.take(id) else {
            return Vec::new();
        };
        let mut updates = match settled_as(&mut offer, outcome) {
            RequestState::Decided(decision) => requests::decided(&offer, decision, false),
            _ => vec![withdrawn(offer.key)],
        };
        // A turn that ended set the status already; only one that waited goes on.
        updates.extend(state.goes_on());
        updates
    });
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
        .spawn(move || match super::open::learn_offers(&again) {
            Ok(()) => again.core.emit(Event::Capabilities),
            Err(error) => again.core.fail_unless_ending(error),
        });
    if let Err(error) = spawned {
        shared
            .core
            .fail(SessionError::NotStarted(ide_agent_core::Cause::new(error)));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::stub;
    use super::*;

    #[test]
    fn agents_and_models_that_cannot_be_read_anew_are_told() {
        let (told, heard) = std::sync::mpsc::channel();
        let (session, supervisor, _dir) = stub::heard("opencode-refresh", move |event| {
            if let Event::Failed(error) = event {
                let _ = told.send(error);
            }
        });
        on_event(&session.shared, &json!({"type": "model.updated", "data": {}}));
        assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(SessionError::Closed));
        supervisor.stop(session.process(), Duration::ZERO);
    }
}
