//! Opening a session, in the order the server needs: the version check, the address the server prints, `GET
//! /api/info`, the event stream (before anything that has events), the agents, models, providers and commands, then the
//! session itself, created or resumed with its messages and the requests that still wait.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use std::time::SystemTime;

use ide_thread::{Status, Update};
use serde_json::Value;

use super::children::{self, Origin};
use super::{SessionError, Shared, events, lock};
use crate::http::{Endpoint, encode};
use crate::mapping::{Mapper, text};

/// How long the server may take to print its address.
const URL_TIMEOUT: Duration = Duration::from_secs(30);

/// How many messages one page of a resumed session's history holds.
const PAGE: u32 = 200;

/// The most pages of history read; a longer session shows its start.
const PAGES: usize = 50;

/// How long a freshly started server may answer without any model, which it does while it still loads its catalogue.
const CATALOGUE_WAIT: Duration = Duration::from_secs(5);

/// How often the models are asked for again meanwhile.
const CATALOGUE_STEP: Duration = Duration::from_millis(250);

/// Runs the handshake; what goes wrong is reported, and an unsupported release also ends the process.
pub(super) fn open(shared: &Arc<Shared>, url: &Receiver<String>) {
    match handshake(shared, url) {
        Ok(()) => {}
        Err(error @ SessionError::Unsupported { .. }) => {
            shared.core.fail(error);
            shared.core.set_stopping();
            shared.close();
            shared.core.stop(ide_agent_core::END_GRACE);
            // The end of the server's output can come late: a process started meanwhile may hold its pipe open.
            shared.finish();
        }
        Err(_) if shared.core.is_ended() => {}
        Err(error) => shared.core.fail(error),
    }
}

fn handshake(shared: &Arc<Shared>, url: &Receiver<String>) -> Result<(), SessionError> {
    let launch = &shared.launch;
    let version = match launch.version {
        Some(known) => crate::version::check(Some(known))?,
        None => crate::version::probe(shared.core.supervisor(), &launch.program, &launch.env)?,
    };
    shared.core.state().caps.version = Some(version);
    ide_agent_core::version::note_unchecked("opencode", version, crate::version::NEWEST_CHECKED);
    let address = url
        .recv_timeout(URL_TIMEOUT)
        .map_err(|_| SessionError::Start("opencode named no address".into()))?;
    let endpoint = Endpoint::new(&address, shared.password.expose()).map_err(SessionError::Http)?;
    *lock(&shared.endpoint) = Some(endpoint);
    let info = shared.request_now("GET", "/api/info", None)?;
    shared.core.state().caps.learn_info(&info);
    events::subscribe(shared)?;
    learn_offers(shared)?;
    let deadline = std::time::Instant::now() + CATALOGUE_WAIT;
    while !shared.core.state().caps.signed_in() && std::time::Instant::now() < deadline && !shared.core.is_ended() {
        std::thread::sleep(CATALOGUE_STEP);
        learn_offers(shared)?;
    }
    open_session(shared)?;
    if launch.resume.is_some() {
        waiting_requests(shared)?;
    }
    shared.core.emit(super::Event::Capabilities);
    if !shared.core.state().caps.signed_in() {
        shared.core.fail(SessionError::SignIn);
    }
    Ok(())
}

/// The agents, models, default model, providers and commands of the project folder; the session works without the
/// commands, so failing to read them keeps those known before.
pub(super) fn learn_offers(shared: &Shared) -> Result<(), SessionError> {
    let location = shared.location();
    let agents = shared.request_now("GET", &format!("/api/agent?{location}"), None)?;
    let models = shared.request_now("GET", &format!("/api/model?{location}"), None)?;
    let default = shared.request_now("GET", &format!("/api/model/default?{location}"), None)?;
    let providers = shared.request_now("GET", &format!("/api/provider?{location}"), None)?;
    let commands = shared.request_now("GET", &format!("/api/command?{location}"), None);
    let mut state = shared.core.state();
    state.caps.learn_agents(&agents);
    state.caps.learn_models(&models);
    state.caps.learn_default(&default);
    state.caps.learn_providers(&providers);
    if let Ok(commands) = commands {
        state.caps.learn_commands(&commands);
    }
    Ok(())
}

pub(super) fn data(result: Value, what: &str) -> Result<Value, SessionError> {
    result
        .get("data")
        .filter(|d| d.get("id").is_some())
        .cloned()
        .ok_or_else(|| SessionError::Malformed(format!("{what} named no session")))
}

/// Every message of the session `id`, oldest first.
pub(super) fn messages(shared: &Shared, id: &str) -> Result<Vec<Value>, SessionError> {
    let base = format!("/api/session/{}/message", encode(id));
    let mut target = format!("{base}?order=asc&limit={PAGE}");
    let mut all = Vec::new();
    for _ in 0..PAGES {
        let mut page = shared.request_now("GET", &target, None)?;
        if let Some(Value::Array(messages)) = page.get_mut("data").map(Value::take) {
            all.extend(messages);
        }
        match page.get("cursor").and_then(|c| c.get("next")).and_then(Value::as_str) {
            Some(cursor) => target = format!("{base}?cursor={}&limit={PAGE}", encode(cursor)),
            None => break,
        }
    }
    Ok(all)
}

fn open_session(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let launch = &shared.launch;
    let (info, history) = match &launch.resume {
        Some(id) => {
            let info = data(
                shared.request_now("GET", &format!("/api/session/{}", encode(id)), None)?,
                "session.get",
            )?;
            (info, Some(messages(shared, id)?))
        }
        None => {
            let body = launch.create_body();
            (
                data(
                    shared.request_now("POST", "/api/session", Some(&body))?,
                    "session.create",
                )?,
                None,
            )
        }
    };
    let id = info.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let updates = {
        let mut state = shared.core.state();
        let state = &mut *state;
        state.caps.learn_session(&info);
        state.mapper.set_session(&id);
        let mut updates = Vec::new();
        if let Some(messages) = &history {
            updates.extend(state.mapper.history(messages, SystemTime::now()));
            if let Some(title) = info.get("title").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                updates.push(Update::Title(title.to_string()));
            }
        }
        updates.extend(header(&mut state.mapper, &state.caps, &id));
        state.session_id = Some(id);
        updates
    };
    shared.core.apply(updates);
    Ok(())
}

/// The thread's head as the opened session sets it.
fn header(mapper: &mut Mapper, caps: &crate::Capabilities, id: &str) -> Vec<Update> {
    let mut updates = mapper.settle(SystemTime::now());
    updates.push(Update::Session(id.to_string()));
    if let Some(model) = caps.effective_model() {
        updates.push(Update::Model(model.id()));
    }
    updates.push(Update::Effort(caps.variant().map(str::to_string)));
    if let Some(mode) = caps.mode() {
        updates.push(Update::Mode(mode.to_string()));
    }
    updates.push(Update::Status(Status::Idle));
    updates
}

/// The permissions and forms of a resumed session, and of its subagents, that wait for an answer; one whose answer
/// is on its way keeps it. Both are read for the whole project folder, so that a subagent's session the session has
/// not met yet, such as one started before it was resumed, is found by its parents.
pub(super) fn waiting_requests(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let location = shared.location();
    let permissions = shared.request_now("GET", &format!("/api/permission/request?{location}"), None)?;
    let forms = shared.request_now("GET", &format!("/api/form?{location}"), None)?;
    let mut strangers = HashSet::new();
    let mut asked = Vec::new();
    for (listed, form) in [(&permissions, false), (&forms, true)] {
        for data in listed.get("data").and_then(Value::as_array).into_iter().flatten() {
            let Some(session) = text(data, "sessionID").filter(|s| !strangers.contains(*s)) else {
                continue;
            };
            let origin = match children::origin(shared, session) {
                Origin::Unknown => children::learn(shared, session),
                known => known,
            };
            if origin == Origin::Unknown {
                strangers.insert(session.to_string());
            } else {
                asked.push((data, form, origin));
            }
        }
    }
    for (data, form, origin) in asked {
        events::ask(shared, data, form, &origin);
    }
    Ok(())
}
