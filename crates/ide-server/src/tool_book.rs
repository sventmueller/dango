//! What the server keeps for the agents that use its tools, and the program they start for them; the work itself is in
//! [`crate::tools`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use ide_agent_core::language::Cancellation;
use ide_connectors::desk::Desk;
use ide_connectors::rights::Role;
use ide_core::LockRepairing;
use ide_core::settings::Settings;
use ide_mcp::catalog::{self, Group, Offered};
use ide_mcp::policy::Caller;
use ide_secrets::SecretStore;

use crate::automation_rights::Own;
use crate::models::Models;
use crate::tabs::{Tabs, place};

/// The first argument with which the server's own program is the agents' tool server, where no app installs one.
pub const COMMAND: &str = "mcp";

/// The connectors a server keeps; none until it opened them.
#[derive(Default)]
pub(crate) struct Connectors {
    pub(crate) desk: OnceLock<Arc<Desk>>,
    /// The models the server asks by itself, whose keys lie beside the services'.
    pub(crate) models: OnceLock<Models>,
    /// Keeps orders that read every file apart from secrets that are about to lie in one.
    pub(crate) keeping: crate::keeping::Keeping,
    /// Where the server keeps what is secret.
    pub(crate) secrets: OnceLock<Arc<dyn SecretStore>>,
    /// Where all of it lies, which no agent in a hull ever sees.
    pub(crate) folder: OnceLock<PathBuf>,
    /// The agents its limited sessions start.
    pub(crate) agents: crate::programs::Programs,
    /// Which of them were signed in a moment ago.
    pub(crate) signed_in: crate::programs::SignedIn,
}

impl Connectors {
    pub(crate) fn desk(&self) -> Option<&Arc<Desk>> {
        self.desk.get()
    }
}

/// The language servers the server runs for agents itself; none until an agent needs one.
#[derive(Default)]
pub(crate) struct CodeServers {
    pub(crate) host: OnceLock<Arc<ide_server_code::Host>>,
    /// Whether the server's own always answer, as on a Linux server, whose projects an app has only as copies.
    pub(crate) alone: AtomicBool,
    /// When a server an app may belong to began to listen for agents.
    pub(crate) since: OnceLock<std::time::Instant>,
}

impl CodeServers {
    /// The app of connection `id` is gone.
    pub(crate) fn app_left(&self, id: u64) {
        if let Some(host) = self.host.get() {
            host.app_left(id);
        }
    }

    pub(crate) fn close(&self) {
        if let Some(host) = self.host.get() {
            host.close();
        }
    }
}

/// Tells one connected agent that its tools changed.
pub(crate) type Change = Arc<dyn Fn() + Send + Sync>;

/// What the server keeps for the agents that use its tools.
#[derive(Default)]
pub(crate) struct ToolServer {
    pub(crate) listens: AtomicBool,
    /// Who had a client carry out a call last, as the client names an agent by its key.
    pub(crate) callers: Mutex<Vec<Who>>,
    /// The sites the user allowed an agent once, by its key.
    pub(crate) sites: Mutex<Vec<(String, String)>>,
    /// Held while an agent starts another or gives one more to do, so that two at once do not both take the last free
    /// place.
    pub(crate) starting: Mutex<()>,
    /// The sessions that take no prompt of an agent yet, as they may work with more freedom than the one that started
    /// them.
    pub(crate) on_hold: Mutex<Vec<u64>>,
    /// The notifications agents sent the user lately, by the agent's key.
    pub(crate) told: Mutex<Vec<(String, std::time::Instant)>>,
    /// The calls a client carries out now.
    pub(crate) carried: Mutex<Vec<Carried>>,
    /// The threads on their way to another agent.
    pub(crate) handing: Mutex<HashSet<String>>,
    pub(crate) apps: Apps,
    pub(crate) code: CodeServers,
    pub(crate) proofs: crate::tool_proofs::Proofs,
    /// Held while what the user allowed for good changes; how often the user took all of it back.
    pub(crate) taken_back: Mutex<u64>,
    /// The connected agents, for when their tools change.
    changes: Mutex<Vec<Weak<dyn Fn() + Send + Sync>>>,
}

impl ToolServer {
    /// Has `change` called whenever the tools change, until it is dropped.
    pub(crate) fn hear_changes(&self, change: &Change) {
        let mut changes = self.changes.lock_or_reset("the agents to tell of changes");
        changes.retain(|change| change.strong_count() > 0);
        changes.push(Arc::downgrade(change));
    }

    pub(crate) fn tell_changes(&self) {
        let changes = self.changes.lock_or_reset("the agents to tell of changes").clone();
        for change in changes.iter().filter_map(Weak::upgrade) {
            change();
        }
    }
}

/// Who calls, and where it works.
#[derive(Debug, Clone)]
pub(crate) struct Who {
    pub(crate) caller: Caller,
    /// What it is to the connectors.
    pub(crate) role: Role,
    /// The automation it works for.
    pub(crate) works_for: Option<Arc<Own>>,
    /// The thread, or the agent outside.
    pub(crate) key: String,
    /// Its name as the user knows it.
    pub(crate) name: String,
    pub(crate) cwd: PathBuf,
    pub(crate) home: Project,
    /// The server's session of it, in whose thread the user is asked; none for one outside and for the own agent, which
    /// runs in the app.
    pub(crate) session: Option<u64>,
    /// What the tabs it opens name it by: its own tab where it has one, whose agent outlives its session.
    pub(crate) leader: String,
    /// Whether another agent leads it.
    pub(crate) led: bool,
    /// Whether it does what another server gave, or took that over.
    pub(crate) is_guest: bool,
}

/// A project of this machine that the user trusts and has open.
#[derive(Debug, Clone)]
pub(crate) struct Project {
    /// The id the server's snapshot names it by.
    pub(crate) id: String,
    pub(crate) folder: PathBuf,
    /// Its name as the user is asked about it: the folder's, or its whole path beside another open one of that name.
    pub(crate) name: String,
    /// The connection of the client that has it open.
    pub(crate) client: Option<u64>,
}

/// A call that a client carries out now.
pub(crate) struct Carried {
    pub(crate) id: String,
    pub(crate) agent: String,
    /// Cancelled as the call ends, however it does.
    pub(crate) over: Cancellation,
}

/// A client that showed windows as it came.
#[derive(Clone)]
pub(crate) struct App {
    /// The number of its connection.
    pub(crate) id: u64,
    /// Its process; none is 0.
    pub(crate) pid: u32,
    /// Whether it is the user's own app, as its signature says where it can.
    pub(crate) proven: bool,
}

#[derive(Default)]
pub(crate) struct Apps(pub(crate) Mutex<Vec<App>>);

/// The folder with the program, its place and the socket.
pub fn folder() -> PathBuf {
    ide_core::data_dir().join(ide_mcp::FOLDER)
}

pub(crate) fn offered(settings: &Settings) -> Offered {
    Offered {
        code: settings.get(&ide_mcp::settings::CODE),
        browser: settings.get(&ide_mcp::settings::BROWSER),
        running: settings.get(&ide_mcp::settings::RUNNING),
        mac: false,
    }
}

/// The program agents start, with what stands before its arguments: the one the app installed, else the server's own.
fn program() -> Option<(PathBuf, Vec<String>)> {
    let installed = folder().join(ide_mcp::PROGRAM);
    if installed.is_file() {
        return Some((installed, Vec::new()));
    }
    let own = std::env::current_exe().ok()?;
    let serves = own.file_name().is_some_and(|name| name == "ide-server");
    serves.then(|| (own, vec![COMMAND.to_owned()]))
}

/// The tools for the agent of `thread`, which works in `folder`; none while the user switched them off.
pub(crate) fn for_thread(
    book: &ToolServer,
    tabs: &Tabs,
    thread: &ide_thread::ThreadId,
    folder: &Path,
) -> Option<ide_session::ToolServer> {
    let settings = Settings::load_user();
    let on = book.listens.load(Ordering::Acquire) && settings.get(&ide_mcp::settings::TOOLS);
    if !on || !place::may_run_in(tabs, folder) {
        return None;
    }
    let (program, mut args) = program()?;
    args.extend([ide_mcp::THREAD_ARG.to_owned(), thread.to_string()]);
    let names = |changes: bool| {
        // The server asks the user itself, also about those it offers only later.
        let offered = Offered {
            mac: true,
            ..offered(&settings)
        };
        catalog::offered(offered)
            .filter(move |tool| (tool.group == Group::CodeChanges) == changes)
            .map(|tool| tool.name.to_owned())
            .collect()
    };
    Some(ide_session::ToolServer {
        name: ide_mcp::SERVER.to_owned(),
        program,
        args,
        unasked: names(false),
        asked: names(true),
        proof: None,
        known: None,
    })
}
