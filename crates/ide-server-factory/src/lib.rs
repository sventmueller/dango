//! The Software Factory in Dango's server (docs/phase-22.md, stage 4, E289): the [`Factory`] the hub hands its
//! clients' factory calls, the [`runtime`] of `ide_leitstand` that serves them on the main thread, the [`here`] factory
//! of a server without the Mac's server app, and the [`Host`] it reaches the hub through.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;

use ide_agent_host::notify::Notice;
use ide_companion::{Detail, OrderAct, Session};
use ide_core::explain::Explained;
use ide_leitstand::LimitedOrder;
use ide_leitstand::wire::AccountLimit;
use ide_session::accounts::{Chosen, Harness};
use ide_session::turns::Turns;
use ide_session::{Command, HandleCall};
use ide_thread::actor::Actor;
use ide_wire::Content;

#[cfg(test)]
mod fake;
pub mod forge;
pub mod host_services;
pub mod order_core;
pub mod runtime;
pub mod standalone;

/// What the iPhone asks of the orders of one folder, in its own ids: an order's session id is
/// `<workspace>-order-<order>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderCall {
    /// The folder's orders as sessions of workspace `workspace`; answers [`OrderAnswer::Sessions`].
    Sessions { workspace: String },
    /// Order `session` of workspace `workspace` as the iPhone shows it; answers [`OrderAnswer::Detail`].
    View { workspace: String, session: String },
    /// The diff of file `file` of order `session`; answers [`OrderAnswer::Detail`].
    Diff {
        workspace: String,
        session: String,
        file: String,
    },
    /// Does `act` with order `session`; answers [`OrderAnswer::Done`].
    Act {
        workspace: String,
        session: String,
        act: OrderAct,
    },
    /// Starts an order from `text`, its first line the title; answers [`OrderAnswer::Done`].
    New(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum OrderAnswer {
    Sessions(Vec<Session>),
    Detail(Box<Detail>),
    Done,
    /// Not carried out, with why in one sentence.
    Refused(String),
    /// The factory did not answer in time, so it may still carry the call out.
    Late,
}

/// What a client asks of a session of the factory's registry, as of every other session.
#[derive(Debug, Clone)]
pub enum OnSession {
    /// Of that client; answers its `ide_session::Reply`.
    Command(Box<Command>, Actor),
    /// Answers its `ide_session::HandleReply`, as late as the agent does.
    Handle(Box<HandleCall>),
    /// Ends the user's session; an order's goes with its order. Answers nothing.
    End,
}

/// Who hears the factory's answer to a client's call, `None` when it has none.
pub type Answer = Box<dyn FnOnce(Option<Content>) + Send>;

/// The Software Factory as the hub reaches it, from the connections' threads.
pub trait Factory: Send + Sync {
    /// Answers the factory call `call` by calling `answer` once, `None` when it has no answer.
    fn call(&self, call: ide_leitstand::wire::Call, answer: Answer);
    /// Answers what client `client` asks of session `id`, numbered after [`ide_wire::FACTORY_SESSIONS`], by calling
    /// `answer` once, `None` when the factory runs no such session.
    fn session(&self, client: u64, id: u64, call: OnSession, answer: Answer) {
        let _ = (client, id, call);
        answer(None);
    }
    /// Client `client` went away; what it followed goes, its orders run on.
    fn client_left(&self, client: u64);
    /// Answers the iPhone's `call` about the orders of the trusted folder `root` by calling `answer` once, `None`
    /// while the factory does not run for that folder.
    fn orders(&self, root: PathBuf, call: OrderCall, answer: Box<dyn FnOnce(Option<OrderAnswer>) + Send>) {
        let _ = (root, call);
        answer(None);
    }
    /// Calls `answer` once with the names of the running orders, which a restart would stop.
    fn running(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        answer(Vec::new());
    }
    /// As [`Factory::running`], with the orders whose Codex session only waits for its next prompt.
    fn running_or_open(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        self.running(answer);
    }
    /// Calls `answer` once with the names of the running orders of the folder `root`.
    fn running_in(&self, root: PathBuf, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        let _ = root;
        answer(Vec::new());
    }
}

pub trait Host: Send + Sync + 'static {
    /// Runs `factory` for the clients' factory calls from now on.
    fn set_factory(&self, factory: Arc<dyn Factory>);
    /// Says that a factory starts, so a client that connects before it runs hears that the server has one.
    fn factory_starts(&self);
    /// Runs no factory, for `why`, which the iPhone hears when it starts an order.
    fn factory_off(&self, why: &'static str);
    /// Tells every client that shows orders the factory's event.
    fn factory_event(&self, event: &ide_leitstand::wire::Event);
    fn broadcast(&self, event: &ide_wire::Event);
    /// Whether a Mac client finished its handshake, which then posts the factory's notifications itself.
    fn has_mac_client(&self) -> bool;
    /// The trusted folders of this machine whose orders run without the app, as the kept workspaces name them.
    fn order_folders(&self) -> Vec<PathBuf>;
    /// Tells the iPhone's bridge that what it shows changed.
    fn wake_companion(&self);
    /// The login shell's environment, as the agent sessions get it.
    fn login_environment(&self) -> Vec<(String, String)>;
    /// The user's rules for CI hosts whose name does not tell the service or is an SSH alias.
    fn ci_host_rules(&self) -> Vec<ide_ci::HostRule>;
    /// The renewed CI tokens of this process the keychain did not take.
    fn unsaved_tokens(&self) -> ide_ci::Unsaved;
    /// Posts `notice` as the server's agent sessions post theirs.
    fn post_notice(&self, notice: &Notice);
    /// The account sessions of `harness` on this machine run with; none for the agent's own login.
    fn agent_account(&self, harness: Harness) -> Option<Chosen> {
        let _ = harness;
        None
    }
    /// Whether orders run without Codex for now, as it could read the secrets this machine keeps in files. Asked right
    /// before one starts, which then counts as running.
    fn keeps_codex_out(&self) -> bool {
        false
    }
    /// The turns of an agent that works on `order` in bounds this machine draws.
    fn limited_turns(self: Arc<Self>, order: LimitedOrder) -> Result<Arc<dyn Turns>, Explained> {
        drop(order);
        Err(ide_leitstand::nowhere())
    }
    /// An account of this machine reached `limit`; the name of the one that takes over, if any.
    fn limit_reached(&self, limit: &AccountLimit) -> Option<String> {
        let _ = limit;
        None
    }
}
