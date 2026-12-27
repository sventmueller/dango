//! Opening a session, in the order the server needs: the version check, the address the server prints, `GET
//! /api/info`, the event stream (before anything that has events), the agents, models, providers and commands, then the
//! session itself, created or resumed with its messages and the requests that still wait.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use std::time::SystemTime;

use ide_thread::{Status, Update};
use serde_json::{Value, json};

use super::children::{self, Origin};
use super::payload::SessionHead;
use super::{SessionError, Shared, events, lock};
use crate::OpenCodeError;
use crate::http::{Endpoint, encode};
use crate::json::{Data, Page, take};
use crate::mapping::{Mapper, text};
use ide_agent_core::json::read;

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
        Err(error @ SessionError::Own(OpenCodeError::Unsupported { .. })) => {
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
        .map_err(|_| SessionError::NotStarted("opencode named no address".into()))?;
    let endpoint = Endpoint::new(&address, shared.password.expose())
        .map_err(|error| SessionError::Own(OpenCodeError::Http(error)))?;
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
        let waiting = waiting_requests(shared)?;
        (shared.core).update(|state| waiting.iter().flat_map(|asked| events::show(state, asked)).collect());
    }
    shared.core.emit(super::Event::Capabilities);
    if !shared.core.state().caps.signed_in() {
        shared.core.fail(SessionError::SignIn(None));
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
    match commands {
        Ok(commands) => state.caps.learn_commands(&commands),
        Err(error) => ide_core::diag::report("opencode: listing the commands", error),
    }
    Ok(())
}

/// The `Session.Info` an answer holds, which goes on as it came to the readers of its parts.
pub(super) fn data(result: Value, what: &str) -> Result<Value, SessionError> {
    Some(take::<Data<Value>>(result).data)
        .filter(|d| read::<SessionHead>(d).id.is_some())
        .ok_or_else(|| SessionError::Own(OpenCodeError::Malformed(format!("{what} named no session"))))
}

/// Every message of the session `id`, oldest first.
pub(super) fn messages(shared: &Shared, id: &str) -> Result<Vec<Value>, SessionError> {
    let base = format!("/api/session/{}/message", encode(id));
    let mut target = format!("{base}?order=asc&limit={PAGE}");
    let mut all = Vec::new();
    for _ in 0..PAGES {
        let page: Page = take(shared.request_now("GET", &target, None)?);
        all.extend(page.data);
        match page.cursor.next {
            Some(cursor) => target = format!("{base}?cursor={}&limit={PAGE}", encode(&cursor)),
            None => return Ok(all),
        }
    }
    ide_core::diag::report(
        "opencode: reading a session's history",
        format_args!("only its first {} messages are shown", all.len()),
    );
    Ok(all)
}

/// Gives the running server the launch's tool server, which no configuration file keeps; the session works without it.
fn add_tools(shared: &Shared) {
    let Some(crate::launch::Tools { name, command, .. }) = &shared.launch.tools else {
        return;
    };
    let target = format!("/api/experimental/mcp/{}?{}", encode(name), shared.location());
    // `codemode` off lists each tool by itself, and `timeout` covers calls that wait for the user.
    let config = json!({"config": {
        "type": "local", "command": command, "disabled": false, "codemode": false,
        "timeout": {"execution": 4_000_000},
    }});
    if let Err(error) = shared.request_now("PUT", &target, Some(&config)) {
        ide_core::diag::report("opencode: adding the app's tools", error);
    }
}

/// Has the session `id`, which opened as `info`, ask for what `asks` says.
fn ask_first(shared: &Shared, id: &str, info: &Value, asks: crate::Asks) -> Result<(), SessionError> {
    let agents = shared.request_now("GET", &format!("/api/agent?{}", shared.location()), None)?;
    let agent = text(info, "agent")
        .or(shared.launch.agent.as_deref())
        .unwrap_or("build");
    let own = crate::asking::of_agent(&agents, agent);
    let rules = json!(crate::asking::rules(&own, asks, shared.launch.tools.as_ref()));
    let target = format!("/api/session/{}", encode(id));
    shared.request_now("PATCH", &target, Some(&json!({"permissions": rules})))?;
    Ok(())
}

fn open_session(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let launch = &shared.launch;
    add_tools(shared);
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
    let head: SessionHead = read(&info);
    let id = head.id().unwrap_or_default().to_string();
    if let Some(asks) = launch.asks {
        ask_first(shared, &id, &info, asks)?;
    }
    shared.core.update(|state| {
        state.caps.learn_session(&info);
        state.mapper.set_session(&id);
        let mut updates = Vec::new();
        if let Some(messages) = &history {
            updates.extend(state.mapper.history(messages, SystemTime::now()));
            if let Some(title) = head.title.filter(|t| !t.is_empty()) {
                updates.push(Update::Title(title));
            }
        }
        updates.extend(header(&mut state.mapper, &state.caps, &id));
        state.session_id = Some(id);
        updates
    });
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

/// A permission or form that waits for the user.
pub(super) struct Waiting {
    pub(super) data: Value,
    pub(super) form: bool,
    /// Who asks, or why nobody could tell.
    pub(super) origin: Result<Origin, SessionError>,
}

impl Waiting {
    pub(super) fn new(data: &Value, form: bool, origin: Result<Origin, SessionError>) -> Waiting {
        Waiting {
            data: data.clone(),
            form,
            origin,
        }
    }

    /// OpenCode's id of the request.
    pub(super) fn id(&self) -> Option<&str> {
        text(&self.data, "id")
    }

    pub(super) fn session(&self) -> &str {
        text(&self.data, "sessionID").unwrap_or_default()
    }
}

/// The permissions and forms of the session and of its subagents that wait for an answer at the server. Both are read
/// for the whole project folder, so that a subagent's session the session has not met yet, such as one started before
/// it was resumed, is found by its parents.
pub(super) fn waiting_requests(shared: &Shared) -> Result<Vec<Waiting>, SessionError> {
    let location = shared.location();
    let permissions = shared.request_now("GET", &format!("/api/permission/request?{location}"), None)?;
    let forms = shared.request_now("GET", &format!("/api/form?{location}"), None)?;
    let mut origins = HashMap::new();
    let mut waiting = Vec::new();
    let (permissions, forms): (Page, Page) = (take(permissions), take(forms));
    for (listed, form) in [(permissions, false), (forms, true)] {
        for data in &listed.data {
            let Some(session) = text(data, "sessionID") else {
                continue;
            };
            let origin = (origins.entry(session.to_owned()))
                .or_insert_with(|| children::place(shared, session, &children::AGAIN))
                .clone();
            if origin != Ok(Origin::Foreign) {
                waiting.push(Waiting::new(data, form, origin));
            }
        }
    }
    Ok(waiting)
}
