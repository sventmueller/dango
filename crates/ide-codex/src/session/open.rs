//! Opening a session, in the order the server requires: the version check, `initialize`, `initialized`, then the
//! account, the thread (`thread/start` or `thread/resume`), the models and the collaboration modes.

use std::sync::Arc;
use std::time::SystemTime;

use ide_agent_core::json::read;
use ide_thread::{Status, Update};
use serde_json::{Value, json};

use super::{After, Event, SessionError, Shared, reply};
use crate::CodexError;
use crate::mapping::{self, Mapper};
use crate::protocol::{ThreadAnswer, ThreadRef, method};

/// Runs the handshake; what goes wrong is reported, and an unsupported release also ends the process.
pub(super) fn open(shared: &Arc<Shared>) {
    match handshake(shared) {
        Ok(()) => {
            if !shared.launch.confined() {
                super::tasks::watch(shared);
            }
        }
        Err(error @ SessionError::Own(CodexError::Unsupported { .. })) => {
            shared.core.fail(error);
            shared.core.stop(ide_agent_core::END_GRACE);
            // The end of the server's output can come late: a process started meanwhile may hold its pipe open.
            shared.finish();
        }
        Err(SessionError::Closed) if shared.core.is_ended() => {}
        Err(error) => shared.core.fail(error),
    }
}

/// The parameters of `initialize`: background terminals and the raw items of code mode need the experimental API.
pub(crate) fn initialize_params() -> Value {
    let product = ide_core::identity();
    json!({
        "clientInfo": {"name": product.name, "title": product.name, "version": product.version},
        "capabilities": {"experimentalApi": true}
    })
}

fn handshake(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let launch = &shared.launch;
    let version = match launch.version {
        Some(known) => crate::version::check(Some(known))?,
        None => crate::version::probe(shared.core.supervisor(), &launch.program, &launch.env)?,
    };
    shared.core.state().caps.version = Some(version);
    ide_agent_core::version::note_unchecked("codex", version, crate::version::NEWEST_CHECKED);
    let result = shared
        .call(method::INITIALIZE, initialize_params(), None, reply::raw)
        .wait()?;
    shared.core.state().caps.learn_initialize(&result);
    shared.core.emit(Event::Capabilities);
    shared.notify(method::INITIALIZED, Value::Null)?;
    let account = shared
        .call(method::ACCOUNT_READ, json!({"refreshToken": false}), None, reply::raw)
        .wait()?;
    let signed_in = {
        let mut state = shared.core.state();
        state.caps.learn_account(&account);
        state.caps.signed_in()
    };
    let subscription = mapping::usage_subscription(&shared.core.state().caps);
    shared.core.apply(vec![subscription]);
    if !signed_in {
        shared.core.fail(SessionError::SignIn(None));
    }
    open_thread(shared, version)?;
    let after: After = Box::new(|result, shared| {
        if let Ok(models) = result {
            shared.core.state().caps.learn_models(models);
            shared.core.emit(Event::Capabilities);
        }
    });
    drop(shared.call(method::MODEL_LIST, json!({}), Some(after), reply::unit));
    if !launch.confined() {
        let after: After = Box::new(|result, shared| {
            if let Ok(modes) = result {
                shared.core.state().caps.learn_collaboration_modes(modes);
                shared.core.emit(Event::Capabilities);
            }
        });
        drop(shared.call(method::COLLABORATION_MODE_LIST, json!({}), Some(after), reply::unit));
    }
    Ok(())
}

fn open_thread(shared: &Arc<Shared>, version: crate::Version) -> Result<(), SessionError> {
    let launch = &shared.launch;
    let resuming = launch.resume.is_some();
    let request = if resuming {
        method::THREAD_RESUME
    } else {
        method::THREAD_START
    };
    let params = launch.open_params(version);
    let result = match shared.call(request, params.clone(), None, reply::raw).wait() {
        Err(SessionError::Own(CodexError::Server(error))) if error.message.contains("experimentalRawEvents") => {
            let mut params = params;
            if let Some(fields) = params.as_object_mut() {
                fields.remove("experimentalRawEvents");
            }
            shared.call(request, params, None, reply::raw).wait()?
        }
        other => other?,
    };
    let thread = read::<ThreadAnswer>(&result).thread;
    let opened: ThreadRef = read(&thread);
    let id = opened
        .id
        .ok_or_else(|| SessionError::Own(CodexError::Malformed(format!("{request} named no thread"))))?;
    let updates = {
        let mut state = shared.core.state();
        let state = &mut *state;
        state.caps.learn_thread(&result);
        state.mapper.set_thread(&id);
        let mut updates = Vec::new();
        if resuming {
            updates.extend(state.mapper.history(&thread, SystemTime::now()));
            state.asides.learn_history(&opened.turns);
        }
        updates.extend(header(&mut state.mapper, &state.caps, &id));
        state.thread_id = Some(id);
        updates
    };
    shared.core.apply(updates);
    shared.core.emit(Event::Capabilities);
    Ok(())
}

/// The thread's head as the opened thread sets it.
fn header(mapper: &mut Mapper, caps: &crate::Capabilities, id: &str) -> Vec<Update> {
    let mut updates = mapper.settle(SystemTime::now());
    updates.push(Update::Session(id.to_string()));
    if let Some(model) = &caps.model {
        updates.push(Update::Model(model.clone()));
    }
    updates.push(Update::Effort(caps.effort.clone()));
    if let Some(mode) = caps.mode() {
        updates.push(Update::Mode(mode.to_string()));
    }
    updates.push(Update::Status(Status::Idle));
    updates
}
