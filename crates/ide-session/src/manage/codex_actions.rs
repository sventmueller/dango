//! The action commands of Codex over its app-server (E203): compacting, forking into a new tab, naming, archiving and
//! deleting the stored thread, writing `AGENTS.md`, and switching the plan mode of the next turns.

use std::path::PathBuf;
use std::rc::Weak;

use ide_codex::{AgentSession, CollaborationMode, Session, SessionError, ThreadSummary};
use ide_core::explain::Explained;
use ide_core::main_soon;
use ide_thread::{ThreadId, UserMessage};
use serde_json::json;
use splat_i18n::t;

use super::Done;
use super::actions::{ActionPlace, ActionTab, Actions, Forget};
use super::codex_map::{failed, too_old};
use crate::agents::CODEX_PRESET;
use crate::history::Resume;

/// What `/init` asks Codex for; English like the file it writes.
const INIT: &str = "Create an AGENTS.md file in the repository root with concise instructions for coding agents working \
in this project: build and test commands, code style, project layout, and rules that are easy to get wrong. Read the \
project first.";

pub(super) struct CodexActions {
    /// The running session; none before it started.
    session: Option<Session>,
    tab: Weak<dyn ActionTab>,
    thread_id: ThreadId,
    cwd: PathBuf,
    forget: Forget,
    /// Whether this process keeps the folder's Codex threads for the session list, which only the app does.
    keeps_threads: bool,
}

impl CodexActions {
    pub(super) fn new(session: Option<Session>, place: ActionPlace) -> CodexActions {
        CodexActions {
            session,
            tab: place.tab,
            thread_id: place.thread_id,
            cwd: place.cwd,
            forget: place.forget,
            keeps_threads: true,
        }
    }

    /// The actions of `session` in the server, which leaves the session list to the app that asked.
    pub(super) fn serving(session: Session, place: ActionPlace) -> CodexActions {
        CodexActions {
            keeps_threads: false,
            ..CodexActions::new(Some(session), place)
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

    /// Stops a running turn and runs `call`, which ends the stored thread; then forgets it in the app's list as
    /// archived or deleted and in the threads kept for the folder.
    fn end_thread(
        &self,
        call: fn(&Session) -> Result<ide_codex::Reply<()>, SessionError>,
        archived: bool,
        done: Done<()>,
    ) {
        let codex_id = self
            .session
            .as_ref()
            .and_then(Session::session_id)
            .filter(|_| self.keeps_threads);
        let (cwd, thread_id, forget) = (self.cwd.clone(), self.thread_id.clone(), self.forget.clone());
        let then = move || {
            if let Some(id) = codex_id {
                crate::history::forget_thread(&cwd, &id);
            }
            main_soon(move || forget(&thread_id, archived));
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
        agent: Some(CODEX_PRESET.to_string()),
    }
}

/// Whether the collaboration modes Codex lists include its plan mode.
fn plans(modes: &[CollaborationMode]) -> bool {
    modes.iter().any(|mode| mode.mode.as_deref() == Some("plan"))
}

/// Puts the next turns of `tab`'s Codex `session` into plan mode or back, says so, and sends `text` as the first
/// request where there is one.
fn switch_plan(tab: &dyn ActionTab, session: &Session, on: bool, text: String) -> Result<(), Explained> {
    session
        .set_option("collaboration", if on { "plan" } else { "default" })
        .map_err(|e| failed(&e))?;
    tab.notice(if on {
        t("Codex plant ab jetzt zuerst.")
    } else {
        t("Codex plant nicht mehr zuerst.")
    });
    if !text.is_empty() {
        tab.dispatch(UserMessage {
            text,
            attachments: Vec::new(),
            message_id: None,
            actor: None,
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
                    .then(|result| {
                        if let Err(error) = result {
                            ide_core::diag::report("letting go of a forked Codex thread", error);
                        }
                    });
                resume(fork)
            });
            done(fork);
        });
    }

    fn rename(&self, name: &str, done: Done<()>) {
        self.on_thread(|session| session.set_name(name), || {}, done);
    }

    fn archive(&self, done: Done<()>) {
        self.end_thread(Session::archive, true, done);
    }

    fn delete(&self, done: Done<()>) {
        self.end_thread(Session::delete, false, done);
    }

    fn init(&self, done: Done<()>) {
        let Some(tab) = self.tab.upgrade() else {
            return done(Err(failed(&SessionError::Closed)));
        };
        tab.dispatch(UserMessage {
            text: INIT.to_string(),
            attachments: Vec::new(),
            message_id: None,
            actor: None,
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
        done(switch_plan(&*tab, session, on, text.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::channel;

    use super::*;
    use crate::agents::Agent;

    /// A tab that keeps the prompts it was sent and the notices it showed.
    #[derive(Default)]
    struct Kept {
        sent: RefCell<Vec<String>>,
        told: RefCell<Vec<String>>,
    }

    impl ActionTab for Kept {
        fn dispatch(&self, message: UserMessage) {
            self.sent.borrow_mut().push(message.text);
        }
        fn notice(&self, text: &str) {
            self.told.borrow_mut().push(text.to_string());
        }
    }

    fn before_start(tab: &Rc<Kept>) -> CodexActions {
        let tab: Rc<dyn ActionTab> = tab.clone();
        let place = ActionPlace {
            agent: Agent::Codex,
            tab: Rc::downgrade(&tab),
            thread_id: ThreadId::new(),
            cwd: PathBuf::from("/p"),
            forget: std::sync::Arc::new(|_, _| panic!("nothing ended")),
            reach: std::sync::Arc::new(|_| None),
        };
        CodexActions::new(None, place)
    }

    /// What `call` answered at once, the reason in words where it failed.
    fn at_once<T: Send + 'static>(call: impl FnOnce(Done<T>)) -> Result<T, String> {
        let (tx, rx) = channel();
        call(Box::new(move |result: Result<T, Explained>| {
            let _ = tx.send(result.map_err(|why| why.0));
        }));
        rx.try_recv().expect("an answer at once")
    }

    #[test]
    fn before_codex_started_the_actions_that_need_it_say_so_and_init_still_asks_for_agents_md() {
        let tab = Rc::new(Kept::default());
        let actions = before_start(&tab);
        let closed = failed(&SessionError::Closed).0;
        assert_eq!(at_once(|done| actions.compact(done)), Err(closed.clone()));
        assert_eq!(at_once(|done| actions.rename("notes", done)), Err(closed.clone()));
        assert_eq!(at_once(|done| actions.archive(done)), Err(closed.clone()));
        assert_eq!(at_once(|done| actions.delete(done)), Err(closed.clone()));
        assert_eq!(at_once(|done| actions.fork(done)).err(), Some(closed.clone()));
        assert_eq!(at_once(|done| actions.plan("first", done)), Err(closed.clone()));
        assert_eq!(at_once(|done| actions.init(done)), Ok(()));
        assert_eq!(*tab.sent.borrow(), [INIT]);
        assert!(tab.told.borrow().is_empty());
        drop(tab);
        assert_eq!(
            at_once(|done| actions.init(done)),
            Err(closed),
            "a closed tab takes no prompt"
        );
    }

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
        assert_eq!(resumed.agent.as_deref(), Some(CODEX_PRESET));
        assert_eq!(resumed.thread, None);
    }
}
