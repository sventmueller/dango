//! What the sessions ask of the app that holds them, and the way back to it from other threads.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent_host::reach::{Rested, Sleeper};
use ide_core::explain::Explained;
use ide_secrets::SecretStore;
use ide_server_client::{Client, Question};
use ide_session::SessionId;
use ide_wire::{Content, TabEntry};

use crate::tabs::{Local, TabStart};
use crate::{Agents, Way};

/// The app as the sessions in servers reach it, handed along on the main thread.
pub trait Host: AgentTabs + ListedTabs {
    /// What the app keeps of the sessions servers run for its tabs.
    fn server_agents(&self) -> &Rc<Agents>;
    /// The way back to this host for work that answers later.
    fn back(&self) -> Back;
    /// The open connection to the app's server.
    fn client(&self) -> Option<Arc<Client>>;
    /// Why nothing is reached of the app's server that runs, where it or the app has to be updated first.
    fn outdated(&self) -> Option<Explained>;
    /// Whether the app is quitting, so nothing ends in a server that is to run on.
    fn is_quitting(&self) -> bool;
    /// Runs `then` once the first look for the app's server at launch is over.
    fn when_settled(&self, then: Settled);
    /// Looks for the app's server again where no connection is open.
    fn look_for_server(&self);
    /// [`Host::look_for_server`] unless a pause before the next look runs.
    fn look_for_server_after_pause(&self);
    /// The user sent the app's server something, so it starts again where they had ended it.
    fn server_needed(&self);
    /// Where the keys of the paired machines are kept.
    fn connections(&self) -> Arc<dyn SecretStore>;
    /// Whether the last look at the machine of the remote workspace of `folder` found a server there.
    fn server_installed(&self, folder: &Path) -> bool;
    /// The way to `session`, one of a factory's in a server, and its number there.
    fn factory_way(&self, session: SessionId) -> Option<(Arc<dyn Way>, u64)>;
    /// Answers `question` of the server of the machine whose stand-ins are in `bin`, which `client` reaches.
    fn asked_there(&self, bin: &Path, client: &Arc<Client>, question: Question) {
        let _ = (bin, question);
        let _ = client;
    }
    /// That server told the news `event` of `addon`.
    fn told_there(&self, addon: &str, event: &Content) {
        let _ = (addon, event);
    }
    /// What a machine's server is told first on every connection, off the main thread.
    fn greeting(&self) -> Greeting;
}

/// What waits for the first look for the app's server.
pub type Settled = Box<dyn FnOnce(&dyn Host)>;

/// What tells a server the app just reached what it has to know; it may block, so it runs off the main thread.
pub type Greeting = fn(&Client);

/// The agent tabs of the app, told of their sessions by the session's id.
pub trait AgentTabs {
    /// The app read news of `session`.
    fn session_fed(&self, session: SessionId);
    fn session_link_changed(&self, session: SessionId);
    /// What the app keeps of `session` changed without news in its thread.
    fn session_changed(&self, session: SessionId);
    /// The whole thread of `session` was read again after its feed missed some.
    fn session_resynced(&self, session: SessionId);
    fn session_shown(&self, session: SessionId) -> bool;
    /// Whether a tab needs `session` awake now.
    fn session_needed(&self, session: SessionId) -> bool;
    /// The tabs on `session` rest on `sleeper` from now on, as it sleeps in its server.
    fn session_rests(&self, session: SessionId, sleeper: &Sleeper);
    fn session_rested(&self, sleeper: &Sleeper, now: &Rested);
    /// Asks after the prompts whose outcome stayed unclear.
    fn retry_unclear(&self);
}

/// The tabs servers keep, as the app follows their lists (docs/phase-30.md).
pub trait ListedTabs {
    /// Reads the tabs of the machine whose stand-ins are in `bin` again.
    fn follow_there(&self, bin: &Path);
    /// Whether an open window follows the tabs of the machine whose stand-ins are in `bin`.
    fn follows_there(&self, bin: &Path) -> bool;
    /// A start of a tab goes to a server; lists read until its answer came are read again.
    fn begin(&self);
    /// The start [`ListedTabs::begin`] noted answered with `entry`, which the agent tab of `thread` shows from now on.
    fn began(&self, thread: Option<String>, entry: Option<&TabEntry>);
    /// [`ListedTabs::began`] for a start in the server of the machine whose stand-ins are in `bin`.
    fn began_there(&self, bin: &Path, thread: Option<String>, entry: Option<&TabEntry>);
    /// How the agent tab of thread `thread` starts its session of `agent` in `folder`; `None` where the app's server
    /// keeps no tab for it.
    fn tab_start(&self, thread: Option<&str>, agent: &str, folder: &Path) -> Option<TabStart>;
    /// [`ListedTabs::tab_start`] in the server `client` reaches of the machine whose stand-ins are in `bin`.
    fn tab_start_there(&self, client: &Client, bin: &Path, thread: Option<&str>, agent: &str) -> Option<TabStart>;
    /// The key `local` opens its tab in the server under, the same for every try.
    fn open_key(&self, local: &Local) -> String;
    /// The open of `local` under its key was refused, so the next try goes under a new one.
    fn open_refused(&self, local: &Local);
}

/// What leads from any thread back to the host on the main thread.
pub trait Return: Send + Sync {
    /// Runs `f` with the host, on the main thread and while the app runs; else `f` does not run.
    fn with(&self, f: &mut dyn FnMut(&dyn Host));
}

/// The way back from other threads to the host on the main thread, which work carries instead of looking the host up
/// when its answer arrives.
#[derive(Clone)]
pub struct Back(Arc<dyn Return>);

impl Back {
    pub fn new(way: impl Return + 'static) -> Back {
        Back(Arc::new(way))
    }

    /// Runs `f` with the host, on the main thread and while the app runs.
    pub fn with<R>(&self, f: impl FnOnce(&dyn Host) -> R) -> Option<R> {
        let mut f = Some(f);
        let mut result = None;
        self.0.with(&mut |cx| {
            if let Some(f) = f.take() {
                result = Some(f(cx));
            }
        });
        result
    }
}
