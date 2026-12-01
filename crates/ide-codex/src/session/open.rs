//! Opening a session, in the order the server requires: the version check, `initialize`, `initialized`, then the
//! account, the thread (`thread/start` or `thread/resume`), the models and the collaboration modes.

use std::sync::Arc;
use std::time::Duration;

use ide_thread::{Status, Update};
use serde_json::{Value, json};

use super::{After, Event, SessionError, Shared, now, reply};
use crate::mapping::{self, Mapper};
use crate::protocol::{method, text};

/// Runs the handshake; what goes wrong is reported, and an unsupported release also ends the process.
pub(super) fn open(shared: &Arc<Shared>) {
    match handshake(shared) {
        Ok(()) => {
            if shared.launch.confinement.is_none() {
                super::tasks::watch(shared);
            }
        }
        Err(error @ SessionError::Unsupported { .. }) => {
            shared.fail(error);
            shared.stopping.store(true, std::sync::atomic::Ordering::SeqCst);
            shared.supervisor.stop(shared.process, Duration::from_millis(500));
            // The end of the server's output can come late: a process started meanwhile may hold its pipe open.
            shared.finish();
        }
        Err(SessionError::Closed) if shared.ended.load(std::sync::atomic::Ordering::SeqCst) => {}
        Err(error) => shared.fail(error),
    }
}

/// The parameters of `initialize` for a user's session: background terminals need the experimental API.
pub(crate) fn initialize_params() -> Value {
    initialize_with(true)
}

/// The parameters of `initialize`; confined work orders do not use the experimental API.
fn initialize_with(experimental: bool) -> Value {
    let product = ide_core::identity::identity();
    json!({
        "clientInfo": {"name": product.name, "title": product.name, "version": product.version},
        "capabilities": {"experimentalApi": experimental}
    })
}

fn handshake(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let launch = &shared.launch;
    let version = match launch.version {
        Some(known) => crate::version::check(Some(known))?,
        None => crate::version::probe(&shared.supervisor, &launch.program, &launch.env)?,
    };
    shared.state().caps.version = Some(version);
    let result = shared
        .call(
            method::INITIALIZE,
            initialize_with(launch.confinement.is_none()),
            None,
            reply::raw,
        )
        .wait()?;
    shared.state().caps.learn_initialize(&result);
    shared.emit(Event::Capabilities);
    shared.notify(method::INITIALIZED, Value::Null)?;
    let account = shared
        .call(method::ACCOUNT_READ, json!({"refreshToken": false}), None, reply::raw)
        .wait()?;
    let signed_in = {
        let mut state = shared.state();
        state.caps.learn_account(&account);
        state.caps.signed_in()
    };
    let subscription = mapping::usage_subscription(&shared.state().caps);
    shared.apply(vec![subscription]);
    if !signed_in {
        shared.fail(SessionError::SignIn);
    }
    open_thread(shared)?;
    let after: After = Box::new(|result, shared| {
        if let Ok(models) = result {
            shared.state().caps.learn_models(models);
            shared.emit(Event::Capabilities);
        }
    });
    drop(shared.call(method::MODEL_LIST, json!({}), Some(after), reply::unit));
    if launch.confinement.is_none() {
        let after: After = Box::new(|result, shared| {
            if let Ok(modes) = result {
                shared.state().caps.learn_collaboration_modes(modes);
                shared.emit(Event::Capabilities);
            }
        });
        drop(shared.call(method::COLLABORATION_MODE_LIST, json!({}), Some(after), reply::unit));
    }
    Ok(())
}

fn open_thread(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let launch = &shared.launch;
    let resuming = launch.resume.is_some();
    let request = if resuming {
        method::THREAD_RESUME
    } else {
        method::THREAD_START
    };
    let result = shared.call(request, launch.open_params(), None, reply::raw).wait()?;
    let thread = result.get("thread").unwrap_or(&Value::Null);
    let id = text(thread, "id")
        .ok_or_else(|| SessionError::Malformed(format!("{request} named no thread")))?
        .to_string();
    let updates = {
        let mut state = shared.state();
        let state = &mut *state;
        state.caps.learn_thread(&result);
        state.mapper.set_thread(&id);
        let mut updates = Vec::new();
        if resuming {
            updates.extend(state.mapper.history(thread, now()));
            state.asides.learn_history(thread);
        }
        updates.extend(header(&mut state.mapper, &state.caps, &id));
        state.thread_id = Some(id);
        updates
    };
    shared.apply(updates);
    shared.emit(Event::Capabilities);
    Ok(())
}

/// The thread's head as the opened thread sets it.
fn header(mapper: &mut Mapper, caps: &crate::Capabilities, id: &str) -> Vec<Update> {
    let mut updates = mapper.settle(now());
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
