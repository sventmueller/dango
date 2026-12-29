//! The language tools that only read (E643): the app that has the project open answers them, as its editors may hold
//! unsaved text, else the server's own language servers. Never both at once: an app that opens the project says so
//! first, and the server's end before the app's start.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ide_mcp::catalog::{Group, Tool};
use ide_mcp::code::{self, Folders};
use ide_mcp::link::{Outcome, Part, Reason};
use ide_process::Supervisor;
use ide_server_code::{Host, Surroundings};
use ide_server_common::origin::Origin;

use super::calls::{Call, Project, Who};
use super::errand;
use crate::hub::Hub;
use crate::tabs::place;

/// How long after its start a server waits for the app it may belong to before it starts a language server, since the
/// app connects anew after a restart and may run one.
const RETURNING: Duration = Duration::from_secs(10);
/// How long a call waits for an app that said it runs the servers of a project to have it open, or to let go of it:
/// one of both follows at once where a window opens or closes.
const CHANGING: Duration = Duration::from_secs(5);
/// How often it looks whether the app is there.
const LOOK: Duration = Duration::from_millis(100);

/// What the language servers have to know of the hub.
struct Around(Weak<Hub>);

impl Surroundings for Around {
    fn trusts(&self, folder: &Path) -> bool {
        let hub = self.0.upgrade();
        hub.is_some_and(|hub| place::trusted(hub.tabs(), folder, false) == Ok(true))
    }

    fn app_has(&self, folder: &Path) -> bool {
        self.0.upgrade().is_some_and(|hub| holder(&hub, folder).is_some())
    }

    fn environment(&self) -> Vec<(String, String)> {
        let hub = self.0.upgrade();
        hub.map(|hub| hub.agents().login_environment().to_vec())
            .unwrap_or_default()
    }
}

/// `alone` is a server without an app, as [`super::start`] says.
pub(super) fn start(hub: &Hub, alone: bool) {
    let servers = &hub.tool_server().code;
    servers.alone.store(alone, Ordering::Release);
    servers.since.get_or_init(Instant::now);
}

/// Whether `tool` only reads code, so that it works without the app.
pub(super) fn reads(tool: &Tool) -> bool {
    // An action is applied by its id, which only the servers that listed it know.
    tool.group == Group::Code && tool.name != "code_actions"
}

fn host(hub: &Arc<Hub>) -> &Arc<Host> {
    let host = &hub.tool_server().code.host;
    host.get_or_init(|| Host::new(Supervisor::global(), Around(Arc::downgrade(hub))))
}

fn is_alone(hub: &Hub) -> bool {
    hub.tool_server().code.alone.load(Ordering::Acquire)
}

/// The connection of the app on this machine that has the project `folder` open and so runs its language servers; none
/// for a server whose projects an app has only as copies.
fn holder(hub: &Hub, folder: &Path) -> Option<u64> {
    if is_alone(hub) {
        return None;
    }
    let real = |folder: &Path| folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    let folder = real(folder);
    let kept = hub.tabs().kept();
    let shown =
        (kept.workspaces.iter()).filter(|workspace| workspace.remote.is_none() && real(&workspace.folder) == folder);
    let mut open = shown
        .filter_map(|workspace| workspace.live.as_ref())
        .map(|live| live.connection);
    open.find(|id| is_local_app(hub, *id))
}

fn is_local_app(hub: &Hub, id: u64) -> bool {
    let is_here = hub
        .connected()
        .get(id)
        .is_some_and(|client| *client.origin() == Origin::Local);
    is_here && errand::is_app(hub, id)
}

/// The app that answers for `project`: the one that has it open, or said that it is about to run its servers.
fn app(hub: &Arc<Hub>, project: &Project) -> Option<u64> {
    if is_alone(hub) {
        return None;
    }
    let claimed = || {
        host(hub)
            .claimed_by(&project.folder)
            .filter(|id| is_local_app(hub, *id))
    };
    holder(hub, &project.folder).or_else(claimed)
}

/// Waits a moment while it is open who answers for `project`: this server just started, or a window opens or closes.
fn settle(hub: &Arc<Hub>, project: &Project, call: &Call) {
    if is_alone(hub) {
        return;
    }
    let (began, since) = (Instant::now(), hub.tool_server().code.since.get());
    while !call.cancel.is_cancelled() && holder(hub, &project.folder).is_none() {
        let open = match app(hub, project) {
            Some(_) => began.elapsed() < CHANGING,
            None => since.is_some_and(|since| since.elapsed() < RETURNING),
        };
        if !open {
            return;
        }
        std::thread::sleep(LOOK);
    }
}

/// The app of connection `client` is about to start its first language server for `folder`, or its last one there
/// ended. Returns once the server's own are gone.
pub(super) fn of_app(hub: &Arc<Hub>, client: u64, folder: &Path, runs: bool) {
    if is_alone(hub) || !is_local_app(hub, client) {
        return;
    }
    let host = host(hub);
    if !runs {
        return host.take_back(client, folder);
    }
    host.hand_over(client, folder);
    // The connection may have ended while this waited, after the hub said so.
    if hub.connected().get(client).is_none() {
        host.app_left(client);
    }
}

/// Answers `call`, one that [`reads`], from the app's language servers or the server's own.
pub(super) fn run(hub: &Arc<Hub>, call: &Call, who: &Who, project: &Project) -> Result<Outcome, Reason> {
    settle(hub, project, call);
    if let Some(app) = app(hub, project) {
        let told = of_the_app(hub, call, who, project, app);
        if told.is_ok() || call.cancel.is_cancelled() || self::app(hub, project).is_some() {
            return told;
        }
    }
    if let Some(told) = own(hub, call, who, project) {
        return Ok(told);
    }
    call.go_on()?;
    let app = app(hub, project).ok_or("The app opened the project meanwhile and closed it again; ask again.")?;
    of_the_app(hub, call, who, project, app)
}

fn of_the_app(hub: &Hub, call: &Call, who: &Who, project: &Project, app: u64) -> Result<Outcome, Reason> {
    let held = Project {
        client: Some(app),
        ..project.clone()
    };
    let told = errand::carry(hub, call, who, &held)?;
    let source = format!(
        "Source: the language servers of the {} app, which know the unsaved text of its editors.",
        ide_product::NAME
    );
    Ok(with(told, &source))
}

/// The answer of the server's own language servers; none where an app took the project over.
fn own(hub: &Arc<Hub>, call: &Call, who: &Who, project: &Project) -> Option<Outcome> {
    let tools = host(hub).tools(&project.folder, &who.cwd, &call.cancel).ok()?;
    let folders = Folders::new(&who.cwd, &project.folder);
    let asked = code::Call {
        tool: call.tool.name,
        arguments: &call.arguments,
        cancel: tools.over(),
    };
    let path = |named: &str| -> PathBuf { who.cwd.join(named) };
    let told = match code::run(&tools, &asked, path, &folders) {
        Ok(text) => Outcome::text(text),
        Err(why) => Outcome::failed(why),
    };
    if tools.was_taken() {
        return None;
    }
    let mut more = tools.notes();
    more.push(format!(
        "Source: the language servers of the {} server, which read the files on disk.",
        ide_product::NAME
    ));
    Some(with(told, &more.join("\n")))
}

/// `told` with `more` below it, outside of what stands there of the project.
fn with(mut told: Outcome, more: &str) -> Outcome {
    match told.parts.last_mut() {
        Some(Part::Text(text)) => {
            text.push('\n');
            text.push_str(more);
        }
        _ => told.parts.push(Part::Text(more.to_owned())),
    }
    told
}
