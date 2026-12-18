//! The calls about the server's agent and terminal tabs (docs/phase-30.md, E436–E438): listing, opening with the
//! session or terminal it runs, starting again, closing on every device, naming, ordering and registering. The iPhone's
//! new threads and terminals open the same way (`cloud/open.rs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockRepairing;

use ide_companion::{Backing, Kind};
use ide_core::explain::Explained;
use ide_session::{PortableLaunch, PortablePath};
use ide_wire::{Call, Event, KnownTab, NewTab, Opening, Reply, TabEntry, TerminalProgram, TerminalSpec};
use splat_i18n::{t, tf};

use super::owned::Refusal;
use super::{Start, Tab};
use crate::cloud::open::{self, Place};
use crate::hub::Hub;

/// How long ending an agent session of a closed tab may take.
const END: Duration = Duration::from_secs(5);

/// A tab that was opened or started, with what runs in it.
#[derive(Debug, Clone)]
pub(crate) struct Opened {
    pub(crate) entry: TabEntry,
    /// The server's number of its agent session.
    pub(crate) session: Option<u64>,
    /// The server's id of its terminal.
    pub(crate) terminal: Option<u64>,
}

/// Answers a call about the tabs.
pub(crate) fn answer(hub: &Hub, call: Call) -> Reply {
    match call {
        Call::Tabs { workspace } => match hub.tabs().tab_lists(workspace.as_deref()) {
            Ok(lists) => Reply::Tabs(lists),
            Err(_) => refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.")),
        },
        // Neither answer is kept: the tab's key and its state are, so a repeat answers how the tab stands now.
        Call::OpenTab(new) => reply_of(open(hub, new)),
        Call::StartTab { tab, launch, .. } => reply_of(start(hub, &tab, launch.as_deref())),
        Call::CloseTab { tab } => {
            close(hub, &tab);
            Reply::Done
        }
        Call::RenameTab { tab, title, revision } => done_or(hub.tabs().rename_tab(&tab, &title, revision)),
        Call::MoveTab { tab, to, revision } => done_or(hub.tabs().move_tab(&tab, to, revision)),
        Call::RegisterTab(known) => match register(hub, known) {
            Ok(entry) => Reply::Tab(entry),
            Err(refusal) => refusal_reply(refusal),
        },
        _ => refused("not a call about the tabs"),
    }
}

/// Whether `call` is one of this module's that may take long, so it runs off the connection's reader.
pub(crate) fn is_slow(call: &Call) -> bool {
    matches!(call, Call::OpenTab(_) | Call::StartTab { .. } | Call::CloseTab { .. })
}

/// Why a tab was not opened or started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotOpened {
    Refused(Explained),
    /// Whether it started is unknown, as its answer did not come in time; the tab stays and a repeat starts it.
    Unclear(Explained),
}

impl NotOpened {
    pub(crate) fn reason(&self) -> &str {
        match self {
            NotOpened::Refused(why) | NotOpened::Unclear(why) => &why.0,
        }
    }
}

impl From<Explained> for NotOpened {
    fn from(why: Explained) -> NotOpened {
        NotOpened::Refused(why)
    }
}

fn reply_of(opened: Result<Opened, NotOpened>) -> Reply {
    match opened {
        Ok(opened) => Reply::Tab(opened.entry),
        Err(NotOpened::Refused(why)) => Reply::Refused { reason: why.0 },
        Err(NotOpened::Unclear(why)) => Reply::Unclear { reason: why.0 },
    }
}

fn done_or(changed: Result<(), Refusal>) -> Reply {
    match changed {
        Ok(()) => Reply::Done,
        Err(refusal) => refusal_reply(refusal),
    }
}

fn refusal_reply(refusal: Refusal) -> Reply {
    match refusal {
        Refusal::Unknown => refused(&gone().0),
        Refusal::Stale(revision) => Reply::Stale(revision),
        Refusal::Refused(reason) => Reply::Refused { reason },
    }
}

fn refused(reason: &str) -> Reply {
    Reply::Refused {
        reason: reason.to_owned(),
    }
}

/// Opens the tab `new` asks for in a workspace of the list; a repeat of the same key gives the tab it opened as it
/// stands now, started again where nothing runs in it.
fn open(hub: &Hub, new: NewTab) -> Result<Opened, NotOpened> {
    let workspace = (hub.tabs().find(&new.workspace))
        .ok_or_else(|| why(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.")))?;
    let place = open::place_of(hub, &workspace).map_err(why)?;
    open_in(hub, &place, new.opening, (new.title, new.at), Some(new.key))
}

/// Opens a tab running `opening` in the workspace of `place`, titled and placed among its tabs as `(title, at)`
/// says, and starts it, unless nothing may run there (E22): then the tab waits for its folder to be trusted. A tab
/// that does not start goes again. The tab keeps `key`, the open's, so a repeat of it opens no second tab (C8).
pub(crate) fn open_in(
    hub: &Hub,
    place: &Place,
    opening: Opening,
    (title, at): (Option<String>, Option<usize>),
    key: Option<String>,
) -> Result<Opened, NotOpened> {
    let (mut tab, given) = new_tab(place, opening, title)?;
    tab.key = key;
    let id = match hub.tabs().insert(&place.folder, tab, at)? {
        super::Inserted::Existing(id) => return again(hub, &id, place, given),
        super::Inserted::New(id) => id,
    };
    if !place.runs() {
        let entry = hub.tabs().entry_of(&id).ok_or_else(gone)?;
        return Ok(Opened {
            entry,
            session: None,
            terminal: None,
        });
    }
    match run(hub, &id, place, given) {
        Ok(opened) => {
            hub.broadcast(&Event::TabsPending);
            Ok(opened)
        }
        Err(NotOpened::Refused(why)) => {
            hub.tabs().discard_tab(&id);
            Err(NotOpened::Refused(why))
        }
        Err(unclear) => Err(unclear),
    }
}

/// The tab `opening` opens in `place`, not yet on the list, with the launch the client gave.
fn new_tab(place: &Place, opening: Opening, title: Option<String>) -> Result<(Tab, Option<PortableLaunch>), Explained> {
    Ok(match opening {
        Opening::Agent { agent, launch } => {
            let title = title.unwrap_or_else(|| crate::cloud::catalogue::name(&agent));
            let launch = match launch {
                Some(json) => Some(parse_launch(&json)?),
                None if crate::cloud::catalogue::agent(&agent).is_none() => {
                    return Err(why(t("Dieser Agent ist auf dem Server nicht installiert.")));
                }
                None => None,
            };
            let start = launch.as_ref().and_then(kept_launch).map(Start::Agent);
            (Tab::kept_new(Kind::Agent, &title, Some(agent), start), launch)
        }
        Opening::Terminal { spec } => {
            let spec = spec.unwrap_or_else(|| login_shell(&place.folder));
            let title = title.unwrap_or_else(|| shell_title(&spec));
            (
                Tab::kept_new(Kind::Terminal, &title, None, Some(Start::Terminal(spec))),
                None,
            )
        }
    })
}

/// The tab `id` an earlier open of the same key made, as it stands now: started again where nothing runs in it and
/// the folder lets it, as after a restart (C7).
fn again(hub: &Hub, id: &str, place: &Place, given: Option<PortableLaunch>) -> Result<Opened, NotOpened> {
    let (workspace, tab) = hub.tabs().tab(id).ok_or_else(gone)?;
    if let Some(running) = running(&workspace, &tab) {
        return Ok(running);
    }
    if !place.runs() {
        let entry = super::listed::entry(&workspace, &tab);
        return Ok(Opened {
            entry,
            session: None,
            terminal: None,
        });
    }
    run(hub, id, place, given)
}

/// Starts what tab `id` runs where nothing runs, `launch` the client's for an agent.
pub(crate) fn start(hub: &Hub, id: &str, launch: Option<&str>) -> Result<Opened, NotOpened> {
    let (workspace, tab) = hub.tabs().tab(id).ok_or_else(gone)?;
    let place = open::place_of(hub, &workspace).map_err(why)?;
    if let Some(running) = running(&workspace, &tab) {
        return Ok(running);
    }
    if !place.runs() {
        return Err(why(t("Dem Ordner ist auf dem Mac noch nicht vertraut.")).into());
    }
    let given = match launch {
        Some(json) => Some(parse_launch(json)?),
        None => None,
    };
    run(hub, id, &place, given)
}

/// What runs in `tab` of `workspace`, if anything does.
fn running(workspace: &super::Workspace, tab: &Tab) -> Option<Opened> {
    (!tab.stopped && (tab.session.is_some() || tab.terminal().is_some())).then(|| Opened {
        entry: super::listed::entry(workspace, tab),
        session: tab.session,
        terminal: tab.terminal(),
    })
}

/// The tabs whose start or close runs, each held while it does, so a second start of the same tab, as a prompt from
/// the iPhone while the tab's opening still starts its agent, waits and joins it rather than starting another, and a
/// close waits for a start to end and then ends what it started (C13).
#[derive(Default)]
pub(crate) struct Starting(Mutex<HashMap<String, Arc<Mutex<()>>>>);

impl Starting {
    fn of(&self, id: &str) -> Arc<Mutex<()>> {
        let mut starting = self.0.lock_repairing("the tabs that start", |_| {});
        Arc::clone(starting.entry(id.to_owned()).or_default())
    }

    /// Forgets tab `id`, which was closed.
    pub(crate) fn forget(&self, id: &str) {
        self.0.lock_repairing("the tabs that start", |_| {}).remove(id);
    }
}

/// Starts the session or terminal of tab `id` in `place` once no other start or close of it runs, unless that one
/// started it; an agent resumes the conversation it had. What started for a tab that went meanwhile is ended.
fn run(hub: &Hub, id: &str, place: &Place, given: Option<PortableLaunch>) -> Result<Opened, NotOpened> {
    let gate = hub.tabs().starting().of(id);
    let _alone = gate.lock_repairing("the start of a tab", |_| {});
    let (workspace, tab) = hub.tabs().tab(id).ok_or_else(gone)?;
    if let Some(running) = running(&workspace, &tab) {
        return Ok(running);
    }
    if tab.kind == Kind::Terminal {
        return run_terminal(hub, id, place, &tab);
    }
    let agent = tab.agent.clone().unwrap_or_default();
    let ours = given.is_none();
    let launch = agent_launch(hub, &tab, place, given)?;
    let session = match open::start(hub, &launch) {
        open::Launched::Started(session) => session,
        open::Launched::NotStarted(None) => return Err(why(t("Der Agent ist auf dem Server nicht gestartet.")).into()),
        open::Launched::NotStarted(Some(reason)) => {
            return Err(why(&tf("Der Agent ist auf dem Server nicht gestartet: {}", &[&reason])).into());
        }
        open::Launched::Unclear => {
            return Err(NotOpened::Unclear(why(t("Der Server hat zu lange nicht geantwortet."))));
        }
    };
    let conversation = (launch.resume.clone().or_else(|| launch.session_id.clone())).unwrap_or_default();
    let start = kept_launch(&launch).map(Start::Agent);
    let Some(entry) = (hub.tabs()).started(id, Backing::Agent(conversation), Some(session), start) else {
        end_session(hub, session);
        return Err(gone().into());
    };
    if ours && !matches!(launch.path, PortablePath::Claude { .. }) {
        open::choose_for(hub, session, &agent);
    }
    Ok(Opened {
        entry,
        session: Some(session),
        terminal: None,
    })
}

fn run_terminal(hub: &Hub, id: &str, place: &Place, tab: &Tab) -> Result<Opened, NotOpened> {
    let spec = match &tab.start {
        Some(Start::Terminal(spec)) => spec.clone(),
        _ => login_shell(&place.folder),
    };
    let terminal =
        (hub.terminals().open(spec)).map_err(|_| why(t("Das Terminal ist auf dem Server nicht gestartet.")))?;
    let Some(entry) = hub.tabs().started(id, Backing::Terminal(terminal), None, None) else {
        hub.terminals().close(terminal);
        return Err(gone().into());
    };
    Ok(Opened {
        entry,
        session: None,
        terminal: Some(terminal),
    })
}

/// The launch tab `tab` starts with in `place`: the client's, the kept one or the server's own, resuming the
/// conversation it had. Claude resumes only a conversation it saved; one never prompted starts afresh under the same
/// id, as `--resume` refuses an id it has no transcript of.
fn agent_launch(
    hub: &Hub,
    tab: &Tab,
    place: &Place,
    given: Option<PortableLaunch>,
) -> Result<PortableLaunch, Explained> {
    let agent = tab.agent.clone().unwrap_or_default();
    let kept = match &tab.start {
        Some(Start::Agent(value)) => serde_json::from_value::<PortableLaunch>(value.clone()).ok(),
        _ => None,
    };
    let mut launch = (given.or(kept))
        .or_else(|| open::launch(hub, &agent, place))
        .ok_or_else(|| why(t("Dieser Agent ist auf dem Server nicht installiert.")))?;
    launch.trusted = place.trusted;
    launch.checkpoints &= place.trusted;
    if let Some(conversation) = tab.conversation() {
        let claude = matches!(launch.path, PortablePath::Claude { .. });
        let env = if claude {
            hub.agents().login_environment()
        } else {
            Vec::new()
        };
        let saved = (claude.then(|| ide_session::history::transcript(&env, &place.folder, conversation))).flatten();
        // A rewind resumes the conversation it goes back in.
        let rewinds = matches!(launch.path, PortablePath::Claude { rewind: Some(_), .. });
        if claude && saved.is_none() && !rewinds {
            launch.resume = None;
            launch.session_id = Some(conversation.to_owned());
        } else {
            launch.resume = Some(conversation.to_owned());
            launch.session_id = None;
        }
        if launch.thread.is_none()
            && let Some(path) = saved
        {
            launch.thread = earlier(conversation, &place.folder, &path);
        }
    }
    Ok(launch)
}

/// The thread of Claude's conversation `conversation` in `folder` as its transcript at `path` holds it, so a session
/// that resumes it shows its earlier lines, as the Mac's tab does; Claude does not send them again on a resume.
fn earlier(conversation: &str, folder: &std::path::Path, path: &std::path::Path) -> Option<ide_thread::Thread> {
    let fresh = ide_thread::Thread::new(
        ide_thread::ThreadId::from(conversation),
        ide_session::agents::CLAUDE,
        folder,
    );
    match ide_session::history::rebuild(fresh, path) {
        Ok(thread) => Some(thread),
        Err(error) => {
            ide_core::diag::report(
                "server",
                format!("the transcript of a resumed tab was not read: {error}"),
            );
            None
        }
    }
}

/// Ends agent session `session`, waiting a while for it.
fn end_session(hub: &Hub, session: u64) {
    let (sender, receiver) = std::sync::mpsc::channel();
    hub.agents().end(
        session,
        Box::new(move |reply| {
            let _ = sender.send(reply);
        }),
    );
    let _ = receiver.recv_timeout(END);
}

/// Closes tab `id` on every device and ends what runs in it (E438), once a start of it that runs ended; one already
/// gone counts as closed.
pub(crate) fn close(hub: &Hub, id: &str) {
    let gate = hub.tabs().starting().of(id);
    let taken = {
        let _alone = gate.lock_repairing("the start of a tab", |_| {});
        hub.tabs().take_tab(id)
    };
    hub.tabs().starting().forget(id);
    let Some(tab) = taken else {
        return;
    };
    if let Some(terminal) = tab.terminal() {
        hub.terminals().close(terminal);
    }
    if let Some(session) = tab.session.filter(|_| !tab.stopped) {
        end_session(hub, session);
    }
}

fn register(hub: &Hub, known: KnownTab) -> Result<TabEntry, Refusal> {
    let start = match known.launch.as_deref() {
        Some(json) => Some(Start::Agent(
            kept_launch(&parse_launch(json).map_err(|error| Refusal::Refused(error.0))?).ok_or(Refusal::Unknown)?,
        )),
        None => None,
    };
    let start = start.or_else(|| {
        let workspace = hub.tabs().find(&known.workspace)?;
        (known.kind == ide_wire::TabKind::Terminal).then(|| Start::Terminal(login_shell(&workspace.folder)))
    });
    hub.tabs().register(known, start)
}

fn gone() -> Explained {
    why(t("Die Sitzung gibt es auf dem Server nicht mehr."))
}

fn why(text: &str) -> Explained {
    Explained(text.to_owned())
}

fn parse_launch(json: &str) -> Result<PortableLaunch, Explained> {
    serde_json::from_str(json).map_err(|error| Explained(format!("not a launch: {error}")))
}

/// What the server keeps of `launch` to start it again after a restart: without the client's environment, which may
/// hold secrets, the login shell's of this machine taking its place, and without the thread. Only a launch of an agent
/// the server starts from its name is kept.
pub(crate) fn kept_launch(launch: &PortableLaunch) -> Option<serde_json::Value> {
    let named = matches!(
        launch.path,
        PortablePath::Claude { .. } | PortablePath::Codex { .. } | PortablePath::OpenCode { .. }
    );
    if !named {
        return None;
    }
    let mut kept = launch.clone();
    if !kept.env.is_empty() {
        kept.env.clear();
        kept.there
            .get_or_insert_with(|| (kept.folder.clone(), kept.folder.clone()));
    }
    kept.thread = None;
    kept.resume = None;
    serde_json::to_value(kept).ok()
}

/// The server's login shell in `folder`, as a new terminal tab runs it.
pub(crate) fn login_shell(folder: &std::path::Path) -> TerminalSpec {
    TerminalSpec {
        program: TerminalProgram::LoginShell(ide_core::shell_env::user_shell()),
        cwd: folder.to_path_buf(),
        columns: 100,
        rows: 30,
        env: Vec::new(),
        shell_integration: true,
        ssh_integration: false,
        scrollback: 10_000,
        name: None,
    }
}

/// The name of the shell or program `spec` runs, as its tab's title.
pub(crate) fn shell_title(spec: &TerminalSpec) -> String {
    let program = match &spec.program {
        TerminalProgram::LoginShell(shell) => shell.as_path(),
        TerminalProgram::Command { program, .. } => program.as_path(),
        TerminalProgram::Ssh(_) => return "ssh".to_owned(),
    };
    program
        .file_name()
        .map_or_else(|| "shell".to_owned(), |name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests;
