//! The action commands of a session that another process runs, the server (E291): that process calls the agent, and
//! what concerns the tab, its notices, its prompts and forgetting an ended thread, stays in the app.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::channel;

use ide_core::explain::Explained;
use ide_core::json::named_field;
use ide_core::main_soon;
use ide_thread::{ThreadId, UserMessage};
use serde::{Deserialize, Serialize};

use super::Done;
use super::actions::{ActionPlace, ActionTab, Actions};
use crate::agents::{Agent, CODEX_PRESET, OPENCODE_PRESET};
use crate::handle::{Handle, HandleCall, HandleReply, Inner, Remote};
use crate::history::Resume;
use crate::launch::PathKind;

named_field!(of_task, task);

/// An action command for the process that runs the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActCall {
    Compact,
    Fork,
    Rename {
        title: String,
        /// The revision of the list of sessions the user saw; the client that has the list puts it in.
        revision: u64,
    },
    Archive,
    Delete,
    Init,
    Plan(#[serde(with = "of_task")] String),
}

/// What an action command did in the process that runs the session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acted {
    /// The agent's id of the conversation a fork goes on in.
    pub conversation: Option<String>,
    /// The fork's title.
    pub title: Option<String>,
    /// What it would have told the tab.
    pub notices: Vec<String>,
    /// The prompts it would have sent in the tab.
    pub prompts: Vec<String>,
}

/// The action commands of a tab whose session runs in another process.
pub(crate) struct RemoteActions {
    remote: Remote,
    thread_id: ThreadId,
    cwd: PathBuf,
    forget: fn(&ThreadId, bool),
    reach: fn(&ThreadId) -> Option<Rc<dyn ActionTab>>,
}

impl RemoteActions {
    pub(crate) fn new(remote: Remote, place: ActionPlace) -> RemoteActions {
        RemoteActions {
            remote,
            thread_id: place.thread_id,
            cwd: place.cwd,
            forget: place.forget,
            reach: place.reach,
        }
    }

    /// Sends `call` and hands `done` its outcome, read by `read`, on another thread.
    fn send<T: Send + 'static>(&self, call: ActCall, read: impl FnOnce(Acted) -> T + Send + 'static, done: Done<T>) {
        self.remote.then(HandleCall::Act(call), acted, move |acted| {
            done(acted.map(read));
        });
    }

    /// Sends `call`, which concerns the tab, without waiting for it; once it answered, tells and sends in the tab, on
    /// the main thread, what it would have.
    fn ask(&self, call: ActCall, done: Done<()>) {
        let (thread_id, reach) = (self.thread_id.clone(), self.reach);
        self.remote.then(HandleCall::Act(call), acted, move |acted| {
            main_soon(move || {
                done(acted.map(|acted| {
                    if let Some(tab) = reach(&thread_id) {
                        told(&*tab, acted.notices, acted.prompts);
                    }
                }));
            });
        });
    }

    /// Archives or deletes the stored thread there, then forgets it here as `CodexActions` does.
    fn end(&self, call: ActCall, archived: bool, done: Done<()>) {
        let agent_id = self.remote.text(HandleCall::SessionId);
        let (cwd, thread_id, forget) = (self.cwd.clone(), self.thread_id.clone(), self.forget);
        let codex = self.remote.kind == PathKind::Codex;
        self.send(
            call,
            drop,
            Box::new(move |result: Result<(), Explained>| {
                if result.is_ok() {
                    if let Some(id) = agent_id.filter(|_| codex) {
                        crate::history::forget_thread(&cwd, &id);
                    }
                    main_soon(move || forget(&thread_id, archived));
                }
                done(result);
            }),
        );
    }
}

/// Tells `tab` the `notices` and sends it the `prompts` an action in the process that runs the session would have.
fn told(tab: &dyn ActionTab, notices: Vec<String>, prompts: Vec<String>) {
    for notice in &notices {
        tab.notice(notice);
    }
    for text in prompts {
        tab.dispatch(UserMessage {
            text,
            attachments: Vec::new(),
            message_id: None,
            actor: None,
        });
    }
}

/// The outcome in `reply`; a process that did not answer is as good as a closed session.
fn acted(reply: Option<HandleReply>) -> Result<Acted, Explained> {
    match reply {
        Some(HandleReply::Acted(acted)) => acted,
        _ => Err(crate::words::gone()),
    }
}

impl Actions for RemoteActions {
    fn compact(&self, done: Done<()>) {
        self.send(ActCall::Compact, drop, done);
    }

    fn fork(&self, done: Done<Resume>) {
        let agent = match self.remote.kind {
            PathKind::OpenCode => OPENCODE_PRESET,
            _ => CODEX_PRESET,
        };
        self.send(
            ActCall::Fork,
            move |fork| Resume {
                session: fork.conversation.unwrap_or_default(),
                thread: None,
                title: fork.title,
                transcript: None,
                agent: Some(agent.to_string()),
            },
            done,
        );
    }

    fn rename(&self, name: &str, done: Done<()>) {
        let (title, revision) = (name.to_string(), 0);
        self.send(ActCall::Rename { title, revision }, drop, done);
    }

    fn archive(&self, done: Done<()>) {
        self.end(ActCall::Archive, true, done);
    }

    fn delete(&self, done: Done<()>) {
        self.end(ActCall::Delete, false, done);
    }

    fn init(&self, done: Done<()>) {
        self.ask(ActCall::Init, done);
    }

    fn plan(&self, text: &str, done: Done<()>) {
        self.ask(ActCall::Plan(text.to_string()), done);
    }
}

/// A tab in the process that runs the session, which keeps what the actions would tell and send in it.
#[derive(Default)]
struct Kept {
    notices: RefCell<Vec<String>>,
    prompts: RefCell<Vec<String>>,
}

impl ActionTab for Kept {
    fn dispatch(&self, message: UserMessage) {
        self.prompts.borrow_mut().push(message.text);
    }

    fn notice(&self, text: &str) {
        self.notices.borrow_mut().push(text.to_string());
    }
}

/// Carries out `call` on the session behind `handle` in this process, which runs it, and hands `done` the outcome.
pub(crate) fn serve(call: ActCall, handle: &Handle, done: Box<dyn FnOnce(HandleReply) + Send>) {
    let kept = Rc::new(Kept::default());
    let tab: Rc<dyn ActionTab> = kept.clone();
    // Codex's own actions ignore the agent; any other session gets none, which Codex before its start would not say.
    let place = ActionPlace {
        agent: Agent::Claude,
        tab: Rc::downgrade(&tab),
        thread_id: ThreadId::new(),
        cwd: PathBuf::new(),
        forget: |_, _| {},
        reach: |_| None,
    };
    let actions: Box<dyn Actions> = match handle.inner() {
        Inner::Codex(session) => Box::new(super::codex_actions::CodexActions::serving(session.clone(), place)),
        Inner::OpenCode(session) => Box::new(super::opencode_actions::OpenCodeActions::new(session.clone())),
        _ => super::actions::actions(None, place),
    };
    let reply = |result: Result<(), Explained>| HandleReply::Acted(result.map(|()| Acted::default()));
    match call {
        ActCall::Compact => actions.compact(Box::new(move |r| done(reply(r)))),
        ActCall::Rename { title, .. } => actions.rename(&title, Box::new(move |r| done(reply(r)))),
        ActCall::Archive => actions.archive(Box::new(move |r| done(reply(r)))),
        ActCall::Delete => actions.delete(Box::new(move |r| done(reply(r)))),
        ActCall::Fork => actions.fork(Box::new(move |r| {
            done(HandleReply::Acted(r.map(|resume| Acted {
                conversation: Some(resume.session),
                title: resume.title,
                ..Acted::default()
            })));
        })),
        ActCall::Init | ActCall::Plan(_) => {
            // Both answer before they return, having told and sent in the tab what the app's tab then shows.
            let (tx, rx) = channel();
            let answered: Done<()> = Box::new(move |result| {
                let _ = tx.send(result);
            });
            match call {
                ActCall::Plan(text) => actions.plan(&text, answered),
                _ => actions.init(answered),
            }
            let result = rx.try_recv().unwrap_or_else(|_| Err(crate::words::gone()));
            done(HandleReply::Acted(result.map(|()| Acted {
                notices: kept.notices.take(),
                prompts: kept.prompts.take(),
                ..Acted::default()
            })));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_that_does_not_answer_counts_as_a_closed_session() {
        assert_eq!(acted(None), Err(crate::words::gone()));
        let answered = Acted {
            conversation: Some("thr_2".into()),
            title: Some("Fork".into()),
            notices: vec!["planned".into()],
            prompts: vec!["first".into()],
        };
        assert_eq!(acted(Some(HandleReply::Acted(Ok(answered.clone())))), Ok(answered));
        assert_eq!(acted(Some(HandleReply::Done)), Err(crate::words::gone()));
    }

    #[test]
    fn the_calls_and_their_outcome_cross_the_wire_unchanged() {
        for call in [
            ActCall::Compact,
            ActCall::Fork,
            ActCall::Rename {
                title: "notes".into(),
                revision: 4,
            },
            ActCall::Archive,
            ActCall::Delete,
            ActCall::Init,
            ActCall::Plan("first".into()),
        ] {
            let text = serde_json::to_string(&HandleCall::Act(call.clone())).unwrap();
            assert_eq!(
                serde_json::from_str::<HandleCall>(&text).unwrap(),
                HandleCall::Act(call)
            );
        }
    }

    #[test]
    fn a_session_without_actions_there_refuses_them() {
        let (tx, rx) = channel();
        let handle = Handle::remote(PathKind::Acp, std::sync::Arc::new(Silent));
        serve(
            ActCall::Compact,
            &handle,
            Box::new(move |reply| {
                let _ = tx.send(reply);
            }),
        );
        let Ok(HandleReply::Acted(acted)) = rx.try_recv() else {
            panic!("an answer at once");
        };
        assert_eq!(acted, Err(super::super::unavailable()));
    }

    /// A link to a process that never answers.
    struct Silent;

    impl crate::handle::HandleLink for Silent {
        fn call(&self, _call: HandleCall) -> Option<HandleReply> {
            None
        }
        fn call_then(&self, _call: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
            done(None);
        }
    }

    /// A link that notes each call and answers it with what it holds.
    struct Notes(std::sync::Mutex<Vec<HandleCall>>, Result<Acted, Explained>);

    impl crate::handle::HandleLink for Notes {
        fn call(&self, _call: HandleCall) -> Option<HandleReply> {
            Some(HandleReply::Text(None))
        }
        fn call_then(&self, call: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
            self.0.lock().unwrap().push(call);
            done(Some(HandleReply::Acted(self.1.clone())));
        }
    }

    fn actions_over(link: &std::sync::Arc<Notes>, kind: PathKind) -> RemoteActions {
        let handle = Handle::remote(kind, link.clone());
        let Inner::Remote(remote) = handle.inner() else {
            panic!("a session of another process");
        };
        let tab: Rc<dyn ActionTab> = Rc::new(Kept::default());
        RemoteActions::new(
            remote.clone(),
            ActionPlace {
                agent: Agent::Claude,
                tab: Rc::downgrade(&tab),
                thread_id: ThreadId::new(),
                cwd: PathBuf::new(),
                forget: |_, _| {},
                reach: |_| None,
            },
        )
    }

    #[test]
    fn every_action_crosses_once_and_its_outcome_comes_back() {
        let answer = Acted {
            conversation: Some("thr_2".into()),
            title: Some("Fork".into()),
            ..Acted::default()
        };
        let link = std::sync::Arc::new(Notes(std::sync::Mutex::default(), Ok(answer)));
        for (kind, agent) in [(PathKind::Codex, CODEX_PRESET), (PathKind::OpenCode, OPENCODE_PRESET)] {
            let actions = actions_over(&link, kind);
            let (tx, rx) = channel();
            actions.fork(Box::new(move |fork| drop(tx.send(fork))));
            let fork = rx.try_recv().unwrap().unwrap();
            assert_eq!(
                (fork.session.as_str(), fork.title.as_deref(), fork.agent.as_deref()),
                ("thr_2", Some("Fork"), Some(agent))
            );
        }
        link.0.lock().unwrap().clear();
        let actions = actions_over(&link, PathKind::Codex);
        let (tx, rx) = channel();
        let done = || -> Done<()> {
            let tx = tx.clone();
            Box::new(move |result| drop(tx.send(result)))
        };
        actions.compact(done());
        actions.rename("notes", done());
        actions.archive(done());
        actions.delete(done());
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Ok(()), Ok(()), Ok(()), Ok(())]);
        actions.init(done());
        actions.plan("first", done());
        let expected = [
            ActCall::Compact,
            ActCall::Rename {
                title: "notes".into(),
                revision: 0,
            },
            ActCall::Archive,
            ActCall::Delete,
            ActCall::Init,
            ActCall::Plan("first".into()),
        ];
        assert_eq!(*link.0.lock().unwrap(), expected.map(HandleCall::Act));
    }

    #[test]
    fn a_refused_action_tells_why_and_forgets_nothing() {
        let link = std::sync::Arc::new(Notes(std::sync::Mutex::default(), Err(Explained("no".into()))));
        let (tx, rx) = channel();
        let mut place = actions_over(&link, PathKind::Codex);
        place.forget = |_, _| panic!("the thread stays");
        place.delete(Box::new(move |result| drop(tx.send(result))));
        assert_eq!(rx.try_recv().unwrap(), Err(Explained("no".into())));
    }

    #[test]
    fn what_an_action_would_have_told_and_sent_there_reaches_the_tab() {
        let kept = Kept::default();
        told(&kept, vec!["planned".into()], vec!["first".into(), "second".into()]);
        assert_eq!(kept.notices.take(), ["planned"]);
        assert_eq!(kept.prompts.take(), ["first", "second"]);
    }

    #[test]
    fn each_action_of_a_session_without_any_is_refused_there() {
        for call in [
            ActCall::Fork,
            ActCall::Rename {
                title: "t".into(),
                revision: 0,
            },
            ActCall::Archive,
            ActCall::Delete,
            ActCall::Init,
            ActCall::Plan("p".into()),
        ] {
            let (tx, rx) = channel();
            let handle = Handle::remote(PathKind::Acp, std::sync::Arc::new(Silent));
            serve(call.clone(), &handle, Box::new(move |reply| drop(tx.send(reply))));
            assert_eq!(
                rx.try_recv().unwrap(),
                HandleReply::Acted(Err(super::super::unavailable())),
                "{call:?}"
            );
        }
    }
}
