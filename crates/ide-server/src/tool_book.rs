//! What the server keeps for the agents that use its tools, and the program they start for them; the work itself is in
//! [`crate::tools`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use ide_agent_core::language::Cancellation;
use ide_core::settings::Settings;
use ide_mcp::catalog::{self, Group, Offered};
use ide_mcp::policy::Caller;

use crate::tabs::{Tabs, place};

/// The first argument with which the server's own program is the agents' tool server, where no app installs one.
pub const COMMAND: &str = "mcp";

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
    pub(crate) proofs: crate::tool_proofs::Proofs,
    /// Held while what the user allowed for good changes; how often the user took all of it back.
    pub(crate) taken_back: Mutex<u64>,
}

/// Who calls, and where it works.
#[derive(Debug, Clone)]
pub(crate) struct Who {
    pub(crate) caller: Caller,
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

/// The processes of the clients that showed windows as they came, by the number of their connection.
#[derive(Default)]
pub(crate) struct Apps(pub(crate) Mutex<Vec<(u64, u32)>>);

/// The folder with the program, its place and the socket.
pub fn folder() -> PathBuf {
    ide_core::data_dir().join(ide_mcp::FOLDER)
}

pub(crate) fn offered(settings: &Settings) -> Offered {
    Offered {
        code: settings.get(&ide_mcp::settings::CODE),
        browser: settings.get(&ide_mcp::settings::BROWSER),
        running: settings.get(&ide_mcp::settings::RUNNING),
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
        catalog::offered(offered(&settings))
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
    })
}
