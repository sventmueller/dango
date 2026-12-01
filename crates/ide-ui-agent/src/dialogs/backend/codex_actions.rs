//! The action commands of Codex over its app-server (E203): compacting, forking into a new tab, naming, archiving and
//! deleting the stored thread, writing `AGENTS.md`, and switching the plan mode of the next turns.

use std::path::PathBuf;
use std::rc::Weak;

use ide_codex::{AgentSession, CollaborationMode, Session, SessionError, ThreadSummary};
use ide_core::explain::Explained;
use ide_thread::{ThreadId, UserMessage};
use ide_ui_common::util::main_soon;
use serde_json::json;
use splat_i18n::t;

use super::Done;
use super::actions::Actions;
use super::codex_map::{failed, too_old};
use crate::source::Resume;
use crate::tab::AgentTab;

/// What `/init` asks Codex for; English like the file it writes.
const INIT: &str = "Create an AGENTS.md file in the repository root with concise instructions for coding agents working \
in this project: build and test commands, code style, project layout, and rules that are easy to get wrong. Read the \
project first.";

pub(super) struct CodexActions {
    /// The running session; none before it started.
    session: Option<Session>,
    tab: Weak<AgentTab>,
    thread_id: ThreadId,
    cwd: PathBuf,
}

impl CodexActions {
    pub(super) fn new(tab: &AgentTab) -> CodexActions {
        CodexActions {
            session: tab.codex_session(),
            tab: tab.me.borrow().clone(),
            thread_id: tab.thread_id.clone(),
            cwd: tab.cwd.clone(),
        }
    }

    fn session(&self) -> Result<&Session, Explained> {
        self.session.as_ref().ok_or_else(|| failed(&SessionError::Closed))
    }

    /// Runs `call` on the session; `done` hears how it ended, after `then` ran on a success.
    fn on_thread(
        &self,
        call: impl FnOnce(&Session) -> Result<ide_codex::Reply<()>, SessionError>,
        then: impl FnOnce() + Send + 'static,
        done: Done<()>,
    ) {
        let started = self.session().and_then(|session| call(session).map_err(|e| failed(&e)));
        match started {
            Ok(reply) => reply.then(move |result| {
                if result.is_ok() {
                    then();
                }
                done(result.map_err(|e| failed(&e)));
            }),
            Err(why) => done(Err(why)),
        }
    }

    /// Stops a running turn and runs `call`, which ends the stored thread; then forgets it in the Agents panel as
    /// `forget` does and in the threads kept for the folder.
    fn end_thread(
        &self,
        call: fn(&Session) -> Result<ide_codex::Reply<()>, SessionError>,
        forget: fn(&ThreadId),
        done: Done<()>,
    ) {
        let codex_id = self.session.as_ref().and_then(Session::session_id);
        let (cwd, thread_id) = (self.cwd.clone(), self.thread_id.clone());
        let then = move || {
            if let Some(id) = codex_id {
                crate::codex::forget_thread(&cwd, &id);
            }
            main_soon(move || forget(&thread_id));
        };
        self.on_thread(
            |session| {
                session.cancel();
                call(session)
            },
            then,
            done,
        );
    }
}

/// The session a fork continues in, which a new tab resumes.
fn resume(fork: ThreadSummary) -> Resume {
    Resume {
        session: fork.id,
        thread: None,
        title: fork.name.filter(|name| !name.is_empty()),
        transcript: None,
        agent: Some(crate::codex::PRESET.to_string()),
    }
}

/// Whether the collaboration modes Codex lists include its plan mode.
fn plans(modes: &[CollaborationMode]) -> bool {
    modes.iter().any(|mode| mode.mode.as_deref() == Some("plan"))
}

/// Puts the next turns of `tab`'s Codex `session` into plan mode or back, says so, and sends `text` as the first
/// request where there is one.
fn switch_plan(tab: &AgentTab, session: &Session, on: bool, text: String) -> Result<(), Explained> {
    session
        .set_option("collaboration", if on { "plan" } else { "default" })
        .map_err(|e| failed(&e))?;
    if let Some(controller) = tab.controller() {
        let said = if on {
            t("Codex plant ab jetzt zuerst.")
        } else {
            t("Codex plant nicht mehr zuerst.")
        };
        ide_ui_common::workspace_host::Notices::show_notice(&controller, said);
    }
    if !text.is_empty() {
        tab.dispatch(UserMessage {
            text,
            attachments: Vec::new(),
            message_id: None,
        });
    }
    Ok(())
}

impl Actions for CodexActions {
    fn compact(&self, done: Done<()>) {
        self.on_thread(Session::compact, || {}, done);
    }

    fn fork(&self, done: Done<Resume>) {
        let session = match self.session() {
            Ok(session) => session.clone(),
            Err(why) => return done(Err(why)),
        };
        let forked = match session.fork(None) {
            Ok(reply) => reply,
            Err(error) => return done(Err(failed(&error))),
        };
        forked.then(move |result| {
            let fork = result.map_err(|e| failed(&e)).map(|fork| {
                // The fork's events come to this connection too until it lets go; the new tab resumes it anew.
                let params = json!({"threadId": fork.id});
                session
                    .request(ide_codex::protocol::method::THREAD_UNSUBSCRIBE, params)
                    .then(|_| {});
                resume(fork)
            });
            done(fork);
        });
    }

    fn rename(&self, name: &str, done: Done<()>) {
        self.on_thread(|session| session.set_name(name), || {}, done);
    }

    fn archive(&self, done: Done<()>) {
        self.end_thread(Session::archive, |id| crate::agent_panel::set_archived(id, true), done);
    }

    fn delete(&self, done: Done<()>) {
        self.end_thread(Session::delete, crate::agent_panel::remove, done);
    }

    fn init(&self, done: Done<()>) {
        let Some(tab) = self.tab.upgrade() else {
            return done(Err(failed(&SessionError::Closed)));
        };
        tab.dispatch(UserMessage {
            text: INIT.to_string(),
            attachments: Vec::new(),
            message_id: None,
        });
        done(Ok(()));
    }

    fn plan(&self, text: &str, done: Done<()>) {
        let session = match self.session() {
            Ok(session) => session,
            Err(why) => return done(Err(why)),
        };
        let Some(tab) = self.tab.upgrade() else {
            return done(Err(failed(&SessionError::Closed)));
        };
        let caps = session.capabilities();
        if !plans(&caps.collaboration_modes) {
            return done(Err(Explained(too_old().to_string())));
        }
        let on = !text.is_empty() || caps.collaboration.as_deref() != Some("plan");
        done(switch_plan(&tab, session, on, text.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(name: &str, mode: Option<&str>) -> CollaborationMode {
        CollaborationMode {
            name: name.into(),
            mode: mode.map(str::to_string),
            model: None,
            reasoning_effort: Some("medium".into()),
        }
    }

    #[test]
    fn plan_mode_is_offered_only_when_codex_lists_it() {
        assert!(plans(&[mode("Plan", Some("plan")), mode("Default", Some("default"))]));
        assert!(!plans(&[mode("Default", Some("default")), mode("Plan", None)]));
        assert!(!plans(&[]));
    }

    #[test]
    fn a_fork_continues_as_a_codex_session_under_its_name() {
        let fork: ThreadSummary = serde_json::from_value(json!({"id": "fork-1", "name": "", "preview": "hi",
            "cwd": "/p", "createdAt": 1, "updatedAt": 2}))
        .expect("a thread");
        let resumed = resume(fork);
        assert_eq!(resumed.session, "fork-1");
        assert_eq!(resumed.title, None, "an empty name is none");
        assert_eq!(resumed.agent.as_deref(), Some(crate::codex::PRESET));
        assert_eq!(resumed.thread, None);
    }
}
