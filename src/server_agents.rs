//! The AI tabs' sessions in the server (E291, docs/phase-22.md): a session whose launch can cross starts there and
//! runs on when the app quits; the rest, and every session while no server answers, stays in the app's registry. A
//! tab that comes back with a session the server still runs joins it instead of starting the agent again. A remote
//! workspace's session runs in the server on its machine where there is one (`remote`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_server::Client;
use ide_session::{
    Command, Driver, Handle, HandleCall, HandleLink, HandleReply, Launch, LaunchError, Reply, SessionId,
};
use ide_thread::{Thread, ThreadId};
use ide_wire::{Call, Reply as WireReply, SERVER_SESSIONS};

use crate::leitstand::Back;

mod remote;

pub(crate) use remote::connect as connect_host;

/// How long a call the main thread waits for may take.
const ASK: Duration = Duration::from_secs(2);
/// How long an agent may take for what it answers later, such as rewinding files.
const LATER: Duration = Duration::from_secs(120);

/// The sessions the AI tabs start, in the server where they can be.
pub(crate) fn tab_sessions(back: Back) -> Rc<dyn ide_ui_agent::Sessions> {
    Rc::new(Routed {
        local: crate::leitstand::tab_sessions(back.clone()),
        back,
        copies: RefCell::default(),
        known: RefCell::default(),
        hosts: remote::Hosts::default(),
    })
}

/// Answers the server's question `id` with what this app's editor knows (E291), sending it off the main thread.
pub(crate) fn asked(cx: &crate::context::AppContext, id: i64, ask: ide_wire::Ask) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let answer = match ask {
        ide_wire::Ask::Diagnostics { root, path } => {
            serde_json::to_string(&ide_ui_lsp::agent_diagnostics(&root).diagnostics(path.as_deref())).ok()
        }
    };
    crate::server_link::off_main(move || {
        let _ = client.call(Call::Answer { id, answer }, ASK);
    });
}

/// Hands the tabs on the server's session `id` what it published, once the server said there is something.
pub(crate) fn fed(cx: &crate::context::AppContext, id: u64) {
    ide_ui_agent::session_fed(cx.agent(), SessionId::new(id));
}

struct Routed {
    local: Rc<dyn ide_ui_agent::Sessions>,
    back: Back,
    /// The threads of the servers' sessions as the tabs here know them.
    copies: RefCell<HashMap<SessionId, Thread>>,
    /// The server's sessions this app run started, joined or ended; a start joins only one that outlived an earlier
    /// run, since another tab may follow the same agent session and an ended one may not have stopped yet.
    known: RefCell<HashSet<SessionId>>,
    /// The servers of remote workspaces' machines and their sessions.
    hosts: remote::Hosts,
}

fn on_server(session: SessionId) -> bool {
    session.get() > SERVER_SESSIONS
}

impl Routed {
    fn client(&self) -> Option<Arc<Client>> {
        self.back.with(|cx| cx.server().client()).flatten()
    }

    /// The server that runs `session` and its id there.
    fn link(&self, session: SessionId) -> Option<(Arc<Client>, u64)> {
        if remote::is_remote(session) {
            return self.hosts.link(session);
        }
        Some((self.client()?, session.get()))
    }

    fn ask(&self, session: SessionId, command: &Command) -> Option<Reply> {
        let (client, id) = self.link(session)?;
        let command = serde_json::to_string(command).ok()?;
        answer(client.call(Call::Session { id, command }, ASK))
    }

    fn take(&self, session: SessionId, subscriber: ide_session::SubscriberId) -> Option<Reply> {
        let Reply::Delta(delta) = self.ask(session, &Command::TakeDelta(subscriber))? else {
            return Some(Reply::Batch(None));
        };
        let mut copies = self.copies.borrow_mut();
        let copy = copies
            .entry(session)
            .or_insert_with(|| Thread::new(ThreadId::new(), "", ""));
        Some(Reply::Batch(delta.map(|delta| delta.into_batch(copy))))
    }

    /// Starts `launch` in the server; `None` when no server answers, so the app's registry takes it.
    fn start_there(&self, launch: &Launch) -> Option<Result<SessionId, LaunchError>> {
        let portable = launch.portable()?;
        let client = self.client()?;
        let found = portable.resume.as_deref().and_then(|resume| running(&client, resume));
        if let Some(found) = found.filter(|found| self.known.borrow_mut().insert(*found)) {
            return Some(Ok(found));
        }
        let text = serde_json::to_string(&portable).ok()?;
        let started: Result<u64, LaunchError> = answer(client.call(Call::StartSession(text), ASK))?;
        let started = started.map(SessionId::new);
        if let Ok(session) = started {
            self.known.borrow_mut().insert(session);
        }
        Some(started)
    }
}

/// The agent's ids of the server's sessions, for the self-test's report.
#[cfg(feature = "selftest")]
pub(crate) fn kept(cx: &crate::context::AppContext) -> Vec<(u64, Option<String>)> {
    let Some(client) = cx.server().client() else {
        return Vec::new();
    };
    let Ok(WireReply::Sessions(ids)) = client.call(Call::Sessions, ASK) else {
        return Vec::new();
    };
    ids.into_iter()
        .map(|id| match ask_handle(&client, id, &HandleCall::SessionId, ASK) {
            Some(HandleReply::Text(text)) => (id, text),
            _ => (id, None),
        })
        .collect()
}

/// The server's session whose agent knows it as `resume`, which a tab coming back joins.
fn running(client: &Client, resume: &str) -> Option<SessionId> {
    let Ok(WireReply::Sessions(ids)) = client.call(Call::Sessions, ASK) else {
        return None;
    };
    ids.into_iter().map(SessionId::new).find(|session| {
        matches!(
            ask_handle(client, session.get(), &HandleCall::SessionId, ASK),
            Some(HandleReply::Text(Some(id))) if id == resume
        )
    })
}

fn answer<T: serde::de::DeserializeOwned>(reply: Result<WireReply, ide_server::CallError>) -> Option<T> {
    match reply {
        Ok(WireReply::Answer(Some(text))) => serde_json::from_str(&text).ok(),
        _ => None,
    }
}

fn ask_handle(client: &Client, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply> {
    let call = serde_json::to_string(call).ok()?;
    answer(client.call(Call::SessionHandle { id, call }, wait))
}

impl ide_ui_agent::Sessions for Routed {
    fn command(&self, session: SessionId, command: Command) -> Option<Reply> {
        if !on_server(session) {
            return self.local.command(session, command);
        }
        match command {
            Command::Take(subscriber) => self.take(session, subscriber),
            command => self.ask(session, &command),
        }
    }

    fn with_local_driver(&self, session: SessionId, f: &mut dyn FnMut(&mut Driver)) -> bool {
        !on_server(session) && self.local.with_local_driver(session, f)
    }

    fn handle(&self, session: SessionId) -> Option<Handle> {
        if !on_server(session) {
            return self.local.handle(session);
        }
        let Reply::State(state) = self.ask(session, &Command::State)? else {
            return None;
        };
        let (client, id) = self.link(session)?;
        let link = ServerHandle { client, id };
        Some(Handle::remote(state.kind, Arc::new(link)))
    }

    fn when_ready(&self, then: Box<dyn FnOnce()>) {
        let ran = self
            .back
            .with(|cx| crate::server_link::when_settled(cx, move |_| then()));
        if ran.is_none() {
            ide_core::diag::report("server", "the app context is gone before a tab came back");
        }
    }

    fn keeps(&self, resume: &str) -> bool {
        self.client().is_some_and(|client| running(&client, resume).is_some())
    }

    fn outlives_app(&self, session: SessionId) -> bool {
        on_server(session)
    }

    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError> {
        if let Some(bin) = ide_remote::registry::bin_for(&launch.folder) {
            return match self.hosts.start(&launch, &bin, &self.back) {
                Some(started) => started,
                None => self.local.start(launch),
            };
        }
        match self.start_there(&launch) {
            Some(started) => started,
            None => self.local.start(launch),
        }
    }

    fn end(&self, session: SessionId) {
        if !on_server(session) {
            return self.local.end(session);
        }
        self.copies.borrow_mut().remove(&session);
        self.known.borrow_mut().insert(session);
        let quitting = self.back.with(|cx| crate::session::is_quitting(cx)).unwrap_or(true);
        let link = match remote::is_remote(session) {
            true => self.hosts.forget(session),
            false => self.client().map(|client| (client, session.get())),
        };
        if let Some((client, id)) = link.filter(|_| !quitting) {
            crate::server_link::off_main(move || {
                let _ = client.call(Call::EndSession { id }, ASK);
            });
        }
    }

    fn intervened(&self, session: SessionId) {
        if !on_server(session) {
            self.local.intervened(session);
        }
    }

    fn model_switched(&self, session: SessionId, model: &str) {
        if !on_server(session) {
            self.local.model_switched(session, model);
        }
    }

    fn answered(&self, session: SessionId, request: &str) {
        if !on_server(session) {
            self.local.answered(session, request);
        }
    }
}

/// The way from a handle to the server's session.
struct ServerHandle {
    client: Arc<Client>,
    id: u64,
}

impl HandleLink for ServerHandle {
    fn call(&self, call: HandleCall) -> Option<HandleReply> {
        ask_handle(&self.client, self.id, &call, ASK)
    }

    fn call_then(&self, call: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
        let client = Arc::clone(&self.client);
        let id = self.id;
        crate::server_link::off_main(move || done(ask_handle(&client, id, &call, LATER)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A served hub without sessions and a client of it; the folder must outlive both.
    pub(super) fn served(name: &str) -> (ide_core::testing::Scratch, Arc<ide_server::Hub>, Arc<Client>) {
        let dir = ide_core::testing::Scratch::new(name);
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = ide_server::Hub::new("9.9.9", |_| {});
        ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
        let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
        (dir, hub, Arc::new(client))
    }

    #[test]
    fn only_the_servers_numbers_are_its_sessions() {
        assert!(!on_server(SessionId::new(1)));
        assert!(!on_server(SessionId::new(SERVER_SESSIONS)));
        assert!(on_server(SessionId::new(SERVER_SESSIONS + 1)));
    }

    #[test]
    fn only_an_answer_the_server_gave_is_read() {
        assert_eq!(answer::<u64>(Ok(WireReply::Answer(Some("5".into())))), Some(5));
        assert_eq!(answer::<u64>(Ok(WireReply::Answer(Some("five".into())))), None);
        assert_eq!(answer::<u64>(Ok(WireReply::Answer(None))), None);
        assert_eq!(answer::<u64>(Ok(WireReply::Done)), None);
        assert_eq!(answer::<u64>(Err(ide_server::CallError::Closed)), None);
    }

    #[test]
    fn a_tab_coming_back_starts_anew_when_the_server_runs_no_session_of_its_agent() {
        let (_dir, _hub, client) = served("sa-running");
        assert_eq!(running(&client, "agent-session-1"), None);
    }

    #[test]
    fn a_handle_of_a_session_the_server_does_not_run_gets_no_answer() {
        let (_dir, _hub, client) = served("sa-handle");
        assert_eq!(ask_handle(&client, 9, &HandleCall::SessionId, ASK), None);
        let link = ServerHandle { client, id: 9 };
        assert_eq!(link.call(HandleCall::SessionId), None);
        let (tell, heard) = std::sync::mpsc::channel();
        link.call_then(
            HandleCall::SessionId,
            Box::new(move |reply| {
                let _ = tell.send(reply);
            }),
        );
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)).ok(), Some(None));
    }
}
