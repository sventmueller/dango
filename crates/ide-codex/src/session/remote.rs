//! Transport and event routing for sessions attached to the shared Codex daemon.

use ide_agent_core::AgentSession;
use std::io::BufRead;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::transport::report;
use super::{After, Event, Reply, Session, SessionError, Shared};
use crate::protocol::{method, text};
use crate::remote::Failure;
use crate::{RemoteControl, ws};

/// The pauses before each read of the daemon's log once it reports `errored`: it writes the failure only after the
/// status, and keeps trying while it stays `errored`.
const FAILURE_READS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_millis(500),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
];

impl Shared {
    pub(super) fn read_websocket(
        self: &std::sync::Arc<Self>,
        reader: &mut impl BufRead,
        upgraded: std::sync::mpsc::Sender<()>,
    ) {
        if let Err(error) = ws::read_upgrade(reader) {
            if !self.core.is_stopping() {
                self.core
                    .fail(SessionError::NotStarted(ide_agent_core::Cause::new(error)));
            }
            return;
        }
        // A writer that is gone failed to send the upgrade, whose answer then never came.
        let _ = upgraded.send(());
        let mut pong = |opcode, payload: Vec<u8>| {
            if opcode == ws::PING
                && let Err(error) = self.send_bytes(ws::frame(ws::PONG, &payload, true))
            {
                report("answering the shared server's ping", &error);
            }
        };
        loop {
            match ws::read_message(reader, ws::Peer::Server, &mut pong) {
                Ok(Some(text)) => self.heard(&text),
                Ok(None) => break,
                Err(_) if self.core.is_stopping() => break,
                Err(error) => {
                    ide_core::diag::report("codex: reading from the shared server", error);
                    break;
                }
            }
        }
    }

    pub(super) fn owns_thread(&self, id: &str) -> bool {
        let state = self.core.state();
        state.thread_id.as_deref().or(self.launch.resume.as_deref()) == Some(id)
            || state.shared_children.contains(id)
            || state.mapper.knows_task_thread(id)
    }

    /// Keeps a tab's transcript and approvals confined to its own thread and descendants.
    pub(super) fn shared_notification(self: &Arc<Self>, method: &str, params: &Value) -> bool {
        if method == "remoteControl/status/changed" {
            self.remote_status(RemoteControl::read(params));
            return false;
        }
        if method == "thread/started" {
            let thread = &params["thread"];
            let Some(id) = text(thread, "id") else { return false };
            if text(thread, "parentThreadId").is_some_and(|parent| self.owns_thread(parent)) {
                self.core.state().shared_children.insert(id.to_string());
            }
            if self.owns_thread(id) {
                return true;
            }
            self.core.state().shared_foreign.insert(id.to_string());
            return false;
        }
        // A thread not yet started for anyone may be a subagent whose first events come before its `thread/started`;
        // those wait in the mapper until its parent is known, so only another client's thread is dropped here.
        text(params, "threadId")
            .is_none_or(|thread| self.owns_thread(thread) || !self.core.state().shared_foreign.contains(thread))
    }

    /// Takes the daemon's Remote Control status, keeping the reason of a failure it reports again.
    fn remote_status(self: &Arc<Self>, status: RemoteControl) {
        let failed = matches!(status, RemoteControl::Failed(_));
        let learn = {
            let mut state = self.core.state();
            let again = failed && matches!(state.remote, RemoteControl::Failed(_));
            if !again {
                state.remote = status;
            }
            failed && !again
        };
        self.core.emit(Event::RemoteControl);
        if learn {
            self.learn_failure();
        }
    }

    /// Reads on a thread of its own why the daemon has no connection to OpenAI, while it reports none.
    fn learn_failure(self: &Arc<Self>) {
        let Some(home) = crate::remote::codex_home(&self.launch.env) else {
            return;
        };
        let weak = Arc::downgrade(self);
        let spawned = std::thread::Builder::new()
            .name("codex-remote-failure".into())
            .spawn(move || {
                for pause in FAILURE_READS {
                    std::thread::sleep(pause);
                    let Some(shared) = weak.upgrade() else { return };
                    if shared.core.is_ended() || !shared.remote_failed() {
                        return;
                    }
                    if let Some(failure) = crate::remote::failure(&home) {
                        shared.remote_failure(failure);
                    }
                }
            });
        if let Err(error) = spawned {
            ide_core::diag::report("reading why Codex's Remote Control failed", error);
        }
    }

    fn remote_failed(&self) -> bool {
        matches!(self.core.state().remote, RemoteControl::Failed(_))
    }

    /// Names `failure` as the reason while the daemon still reports `errored`.
    fn remote_failure(&self, failure: Failure) {
        let changed = {
            let mut state = self.core.state();
            let changed = matches!(state.remote, RemoteControl::Failed(known) if known != failure);
            if changed {
                state.remote = RemoteControl::Failed(failure);
            }
            changed
        };
        if changed {
            self.core.emit(Event::RemoteControl);
        }
    }
}

impl Session {
    /// The last Remote Control status reported by the shared daemon, or off on a private server.
    pub fn remote_control(&self) -> RemoteControl {
        self.shared.core.state().remote.clone()
    }

    /// Disables Remote Control for all of the daemon's clients and saves that choice.
    pub fn disable_remote_control(&self) -> Result<Reply<RemoteControl>, SessionError> {
        if !self.shared.launch.shared || self.is_ended() {
            return Err(SessionError::Closed);
        }
        let after: After = Box::new(|result, shared| {
            if let Ok(result) = result {
                shared.core.state().remote = RemoteControl::read(result);
                shared.core.emit(Event::RemoteControl);
            }
        });
        Ok(self
            .shared
            .call(method::REMOTE_CONTROL_DISABLE, json!({}), Some(after), |result| {
                Ok(RemoteControl::read(&result))
            }))
    }
}
