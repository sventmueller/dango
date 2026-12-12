//! The registry of the factory in the server as the AI tabs reach it: the tab on an order's session and the user's
//! own Claude sessions started from it. The tabs know these sessions by the server's number above
//! [`FACTORY_SESSIONS`], so they never meet the app's own or the server's agent sessions; each tab mirrors the
//! session's thread from the deltas the server hands out.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_leitstand::wire::{Call, TabEvent};
use ide_server::Client;
use ide_session::{
    Command, Driver, Handle, HandleCall, HandleLink, HandleReply, Launch, LaunchError, Reply, SessionId,
};
use ide_thread::{Thread, ThreadId};
use ide_wire::{Call as WireCall, Reply as WireReply};

use crate::leitstand::Back;

/// How long an agent may take for what it answers later, such as rewinding files.
const LATER: Duration = Duration::from_secs(120);

/// Where the tabs' numbers of the factory's sessions begin, below `ide_wire::SERVER_SESSIONS`.
pub(crate) const FACTORY_SESSIONS: u64 = 1 << 47;

/// The factory's registry in the server, as the AI tabs reach it.
pub(crate) fn factory_sessions(back: Back) -> Rc<dyn ide_ui_agent::Sessions> {
    Rc::new(FactorySessions {
        back,
        copies: RefCell::default(),
    })
}

struct FactorySessions {
    back: Back,
    /// The threads of the sessions as the tabs here know them.
    copies: RefCell<HashMap<SessionId, Thread>>,
}

/// The server's number of the tabs' session `session`.
pub(super) fn there(session: SessionId) -> u64 {
    session.get().saturating_sub(FACTORY_SESSIONS)
}

impl FactorySessions {
    fn ask(&self, session: SessionId, command: Command) -> Option<Reply> {
        let call = Call::Session(there(session), command);
        self.back
            .with(|cx| super::ask::<Option<Reply>>(cx, &call))
            .flatten()
            .flatten()
    }

    fn tell(&self, call: &Call) {
        self.back.with(|cx| super::tell(cx, call));
    }

    fn take(&self, session: SessionId, subscriber: ide_session::SubscriberId) -> Option<Reply> {
        let reply = self.ask(session, Command::TakeDelta(subscriber))?;
        Some(laid_onto(&mut self.copies.borrow_mut(), session, reply))
    }
}

/// The server's `reply` to taking a delta as the batch the tab takes, laid onto the copy of `session`'s thread.
pub(super) fn laid_onto(copies: &mut HashMap<SessionId, Thread>, session: SessionId, reply: Reply) -> Reply {
    let Reply::Delta(delta) = reply else {
        return Reply::Batch(None);
    };
    let copy = copies
        .entry(session)
        .or_insert_with(|| Thread::new(ThreadId::new(), "", ""));
    Reply::Batch(delta.map(|delta| delta.into_batch(copy)))
}

/// The tabs' session of the server's answer to starting one; no answer means the server cannot be reached.
pub(super) fn started(answer: Option<Result<u64, LaunchError>>) -> Result<SessionId, LaunchError> {
    let started = answer.unwrap_or_else(|| {
        Err(LaunchError::Start(
            splat_i18n::t("Der Server ist nicht erreichbar.").into(),
        ))
    });
    started.map(|id| SessionId::new(id + FACTORY_SESSIONS))
}

impl ide_ui_agent::Sessions for FactorySessions {
    fn command(&self, session: SessionId, command: Command) -> Option<Reply> {
        match command {
            Command::Take(subscriber) => self.take(session, subscriber),
            command => self.ask(session, command),
        }
    }

    fn with_local_driver(&self, _session: SessionId, _f: &mut dyn FnMut(&mut Driver)) -> bool {
        false
    }

    fn handle(&self, session: SessionId) -> Option<Handle> {
        let Reply::State(state) = self.ask(session, Command::State)? else {
            return None;
        };
        let client = self.back.with(|cx| cx.server().client()).flatten()?;
        let link = FactoryHandle {
            client,
            id: there(session),
        };
        Some(Handle::remote(state.kind, Arc::new(link)))
    }

    fn outlives_app(&self, _session: SessionId) -> bool {
        true
    }

    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError> {
        let portable = launch
            .portable()
            .ok_or_else(|| LaunchError::Start(splat_i18n::t("Diese Sitzung kann nicht im Server laufen.").into()))?;
        started(
            self.back
                .with(|cx| super::ask::<Result<u64, LaunchError>>(cx, &Call::StartUserSession(Box::new(portable))))
                .flatten(),
        )
    }

    fn end(&self, session: SessionId) {
        self.copies.borrow_mut().remove(&session);
        self.tell(&Call::EndUserSession(there(session)));
    }

    fn intervened(&self, session: SessionId) {
        self.tell(&Call::Tab(there(session), TabEvent::Intervened));
    }

    fn model_switched(&self, session: SessionId, model: &str) {
        self.tell(&Call::Tab(there(session), TabEvent::ModelSwitched(model.to_string())));
    }

    fn answered(&self, session: SessionId, request: &str) {
        self.tell(&Call::Tab(there(session), TabEvent::Answered(request.to_string())));
    }
}

/// The way from a handle to a session of the factory's registry in the server, over the factory's call.
pub(super) struct FactoryHandle {
    pub(super) client: Arc<Client>,
    pub(super) id: u64,
}

fn ask_handle(client: &Client, id: u64, call: HandleCall, wait: Duration) -> Option<HandleReply> {
    let text = serde_json::to_string(&Call::Handle(id, call)).ok()?;
    match client.call(WireCall::Factory(text), wait) {
        Ok(WireReply::Answer(Some(answer))) => serde_json::from_str::<Option<HandleReply>>(&answer).ok().flatten(),
        _ => None,
    }
}

impl HandleLink for FactoryHandle {
    fn call(&self, call: HandleCall) -> Option<HandleReply> {
        ask_handle(&self.client, self.id, call, super::ASK)
    }

    fn call_then(&self, call: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
        let client = Arc::clone(&self.client);
        let id = self.id;
        crate::server_link::off_main(move || done(ask_handle(&client, id, call, LATER)));
    }
}
