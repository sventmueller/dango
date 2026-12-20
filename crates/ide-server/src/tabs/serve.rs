//! The calls about the server's agent and terminal tabs (docs/phase-30.md, E436–E438): listing, opening with the
//! session or terminal it runs, starting again, closing on every device, naming, ordering and registering. The iPhone's
//! new threads and terminals open the same way (`cloud/open.rs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockRepairing;
use ide_core::actor::Actor;

use ide_companion::{Backing, Kind};
use ide_core::explain::Explained;
use ide_session::{PortableLaunch, PortablePath};
use ide_wire::{Call, Content, KnownTab, NewTab, Opening, Reply, TabEntry, TerminalProgram, TerminalSpec, refusal};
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

/// Answers a call of `by` about the tabs.
pub(crate) fn answer(hub: &Hub, call: Call, by: &Actor) -> Reply {
    match call {
        Call::Tabs { workspace } => match hub.tabs().tab_lists(workspace.as_deref()) {
            Ok(lists) => Reply::Tabs(lists),
            Err(_) => Reply::refused_as(
                refusal::GONE,
                t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."),
            ),
        },
        Call::OpenTab(new) => reply_of(open(hub, new, by)),
        Call::StartTab { tab, launch, .. } => reply_of(start(hub, &tab, launch.as_ref(), by)),
        Call::CloseTab { tab } => close(hub, &tab, by),
        Call::RenameTab { tab, title, revision } => done_or(hub.tabs().rename_tab(&tab, &title, revision, by)),
        Call::MoveTab { tab, to, revision } => done_or(hub.tabs().move_tab(&tab, to, revision, by)),
        Call::RegisterTab(known) => match register(hub, known, by) {
            Ok(entry) => Reply::Tab(entry),
            Err(refusal) => refusal_reply(refusal),
        },
        _ => Reply::refused("not a call about the tabs"),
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
    /// The tab or its workspace is gone.
    Gone(Explained),
    /// Its folder is not trusted.
    Untrusted(Explained),
    /// What it runs did not start.
    NotStarted(Explained),
    /// Whether it started is unknown, as its answer did not come in time; the tab stays and a repeat starts it.
    Unclear(Explained),
}

impl NotOpened {
    pub(crate) fn reason(&self) -> &str {
        match self {
            NotOpened::Refused(why)
            | NotOpened::Gone(why)
            | NotOpened::Untrusted(why)
            | NotOpened::NotStarted(why)
            | NotOpened::Unclear(why) => &why.0,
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
        Err(NotOpened::Refused(why)) => Reply::refused(why.0),
        Err(NotOpened::Gone(why)) => Reply::refused_as(refusal::GONE, why.0),
        Err(NotOpened::Untrusted(why)) => Reply::refused_as(refusal::UNTRUSTED, why.0),
        Err(NotOpened::NotStarted(why)) => Reply::refused_as(refusal::NOT_STARTED, why.0),
        Err(NotOpened::Unclear(why)) => Reply::refused_as(refusal::UNCLEAR, why.0),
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
        Refusal::Unknown => Reply::refused_as(refusal::GONE, gone_words()),
        Refusal::Stale(revision) => Reply::Refused(ide_wire::Refusal::outdated(revision)),
        Refusal::Refused(reason) => Reply::refused(reason),
    }
}

/// Opens the tab `new` asks for in a workspace of the list; a repeat of the same key gives the tab it opened as it
/// stands now, started again where nothing runs in it.
fn open(hub: &Hub, new: NewTab, by: &Actor) -> Result<Opened, NotOpened> {
    let workspace = (hub.tabs().find(&new.workspace))
        .ok_or_else(|| NotOpened::Gone(why(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."))))?;
    let place = open::place_of(&workspace).map_err(why)?;
    open_in(hub, &place, new.opening, (new.title, new.at), (Some(new.once), by))
}

/// Opens a tab running `opening` in the workspace of `place`, titled and placed among its tabs as `(title, at)`
/// says, and starts it, unless nothing may run there (E22): then the tab waits for its folder to be trusted. A tab
/// that does not start goes again. The tab keeps `key`, the open's, so a repeat of it opens no second tab (C8), and
/// `by`, who opened it.
pub(crate) fn open_in(
    hub: &Hub,
    place: &Place,
    opening: Opening,
    (title, at): (Option<String>, Option<usize>),
    (key, by): (Option<String>, &Actor),
) -> Result<Opened, NotOpened> {
    let (mut tab, given) = new_tab(place, opening, title)?;
    tab.key = key;
    tab.opened_by = Some(by.clone());
    let id = match hub.tabs().insert(&place.folder, tab, at)? {
        super::Inserted::Existing(id) => return again(hub, &id, place, (given, by)),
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
    match run(hub, &id, place, (given, by)) {
        Ok(opened) => Ok(opened),
        Err(NotOpened::Unclear(why)) => Err(NotOpened::Unclear(why)),
        Err(refused) => {
            hub.tabs().discard_tab(&id);
            Err(refused)
        }
    }
}

/// The tab `opening` opens in `place`, not yet on the list, with the launch the client gave.
fn new_tab(place: &Place, opening: Opening, title: Option<String>) -> Result<(Tab, Option<PortableLaunch>), Explained> {
    Ok(match opening {
        Opening::Agent { agent, launch } => {
            let title = title.unwrap_or_else(|| crate::cloud::catalogue::name(&agent));
            let launch = match launch {
                Some(launch) => Some(parse_launch(&launch)?),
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
fn again(
    hub: &Hub,
    id: &str,
    place: &Place,
    (given, by): (Option<PortableLaunch>, &Actor),
) -> Result<Opened, NotOpened> {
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
    run(hub, id, place, (given, by))
}

/// Starts what tab `id` runs for `by` where nothing runs, `launch` the client's for an agent.
pub(crate) fn start(hub: &Hub, id: &str, launch: Option<&Content>, by: &Actor) -> Result<Opened, NotOpened> {
    let (workspace, tab) = hub.tabs().tab(id).ok_or_else(gone)?;
    let place = open::place_of(&workspace).map_err(why)?;
    if let Some(running) = running(&workspace, &tab) {
        return Ok(running);
    }
    if !place.runs() {
        return Err(NotOpened::Untrusted(why(open::not_trusted())));
    }
    let given = match launch {
        Some(launch) => Some(parse_launch(launch)?),
        None => None,
    };
    run(hub, id, &place, (given, by))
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
fn run(hub: &Hub, id: &str, place: &Place, (given, by): (Option<PortableLaunch>, &Actor)) -> Result<Opened, NotOpened> {
    let gate = hub.tabs().starting().of(id);
    let _alone = gate.lock_repairing("the start of a tab", |_| {});
    let (workspace, tab) = hub.tabs().tab(id).ok_or_else(gone)?;
    if let Some(running) = running(&workspace, &tab) {
        return Ok(running);
    }
    if tab.kind == Kind::Terminal {
        return run_terminal(hub, id, place, (&tab, by));
    }
    let agent = tab.agent.clone().unwrap_or_default();
    let ours = given.is_none();
    let launch = agent_launch(hub, &tab, place, given)?;
    may_run_in(hub, &launch.folder)?;
    let session = match open::start(hub, &launch) {
        open::Launched::Started(session) => session,
        open::Launched::NotStarted(reason) => {
            return Err(NotOpened::NotStarted(match reason {
                None => why(t("Der Agent ist auf dem Server nicht gestartet.")),
                Some(reason) => why(&tf("Der Agent ist auf dem Server nicht gestartet: {}", &[&reason])),
            }));
        }
        open::Launched::Unclear => {
            return Err(NotOpened::Unclear(why(t("Der Server hat zu lange nicht geantwortet."))));
        }
    };
    let conversation = (launch.resume.clone().or_else(|| launch.session_id.clone())).unwrap_or_default();
    let start = kept_launch(&launch).map(Start::Agent);
    let Some(entry) = (hub.tabs()).started(id, Backing::Agent(conversation), Some(session), start, by) else {
        end_session(hub, session);
        return Err(gone());
    };
    // The session's start found only what its conversation names, which an agent may not have had a prompt for yet.
    drop(hub.agents().requeue(session, tab_prompts(id)));
    if ours && !matches!(launch.path, PortablePath::Claude { .. }) {
        open::choose_for(hub, session, &agent);
    }
    Ok(Opened {
        entry,
        session: Some(session),
        terminal: None,
    })
}

/// Refuses a program in `folder` where the server may run none: a client names it apart from the workspace its tab is in,
/// whose trust says nothing of it.
fn may_run_in(hub: &Hub, folder: &std::path::Path) -> Result<(), NotOpened> {
    if crate::agents::may_run_in(hub, folder) {
        Ok(())
    } else {
        Err(NotOpened::Untrusted(why(open::not_trusted())))
    }
}

/// Where the kept prompts of tab `id` go.
fn tab_prompts(id: &str) -> crate::agents::Place {
    crate::agents::Place {
        tab: Some(id.to_owned()),
        ..crate::agents::Place::default()
    }
}

fn run_terminal(hub: &Hub, id: &str, place: &Place, (tab, by): (&Tab, &Actor)) -> Result<Opened, NotOpened> {
    let spec = match &tab.start {
        Some(Start::Terminal(spec)) => spec.clone(),
        _ => login_shell(&place.folder),
    };
    may_run_in(hub, &spec.cwd)?;
    let opened = (hub.terminals().open(spec))
        .map_err(|_| NotOpened::NotStarted(why(t("Das Terminal ist auf dem Server nicht gestartet."))))?;
    let terminal = opened.id;
    let Some(entry) = hub.tabs().started(id, Backing::Terminal(terminal), None, None, by) else {
        hub.terminals().close(terminal);
        return Err(gone());
    };
    // It may have ended before the tab named it.
    if !hub.terminals().holds(terminal) {
        hub.tabs().terminal_ended(terminal);
    }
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
/// that resumes it shows its earlier lines, as the Mac's tab does; Claude does not send them again on a resume. It keeps
/// the name its first prompt gave it, which the next prompt would otherwise give it anew.
fn earlier(conversation: &str, folder: &std::path::Path, path: &std::path::Path) -> Option<ide_thread::Thread> {
    let fresh = ide_thread::Thread::new(
        ide_thread::ThreadId::from(conversation),
        ide_session::agents::CLAUDE,
        folder,
    );
    match ide_session::history::rebuild(fresh, path) {
        Ok(mut thread) => {
            if thread.title().is_empty()
                && let Some(title) = first_prompt(&thread).map(ide_thread::title_from)
            {
                let _ = thread.apply(ide_thread::Update::Title(title));
            }
            Some(thread)
        }
        Err(error) => {
            ide_core::diag::report(
                "server",
                format!("the transcript of a resumed tab was not read: {error}"),
            );
            None
        }
    }
}

/// The text of the first message of `thread` that has any.
fn first_prompt(thread: &ide_thread::Thread) -> Option<&str> {
    let mut entries = thread.entries(&ide_thread::Lane::Main).iter();
    entries.find_map(|entry| match &entry.kind {
        ide_thread::EntryKind::UserMessage(message) if !message.text.trim().is_empty() => Some(message.text.as_str()),
        _ => None,
    })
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

/// Closes tab `id` for `by` on every device and ends what runs in it (E438), once a start of it that runs ended; one
/// already gone counts as closed. One whose close could not be kept runs on, and the answer says so.
pub(crate) fn close(hub: &Hub, id: &str, by: &Actor) -> Reply {
    let gate = hub.tabs().starting().of(id);
    let taken = {
        let _alone = gate.lock_repairing("the start of a tab", |_| {});
        hub.tabs().take_tab(id, by)
    };
    let taken = match taken {
        Ok(taken) => taken,
        Err(refusal) => return refusal_reply(refusal),
    };
    hub.tabs().starting().forget(id);
    let Some(tab) = taken else {
        return Reply::Done;
    };
    if let Some(terminal) = tab.terminal() {
        hub.terminals().close(terminal);
    }
    if let Some(session) = tab.session.filter(|_| !tab.stopped) {
        end_session(hub, session);
    }
    hub.agents().close_prompts(&crate::agents::Place {
        conversation: tab.conversation().map(str::to_owned),
        ..tab_prompts(&tab.id)
    });
    Reply::Done
}

fn register(hub: &Hub, known: KnownTab, by: &Actor) -> Result<TabEntry, Refusal> {
    let start = match known.launch.as_ref() {
        Some(launch) => Some(Start::Agent(
            kept_launch(&parse_launch(launch).map_err(|error| Refusal::Refused(error.0))?).ok_or(Refusal::Unknown)?,
        )),
        None => None,
    };
    let start = start.or_else(|| {
        let workspace = hub.tabs().find(&known.workspace)?;
        (known.kind == ide_wire::TabKind::Terminal).then(|| Start::Terminal(login_shell(&workspace.folder)))
    });
    hub.tabs().register(known, start, by)
}

fn gone() -> NotOpened {
    NotOpened::Gone(why(gone_words()))
}

fn gone_words() -> &'static str {
    t("Die Sitzung gibt es auf dem Server nicht mehr.")
}

fn why(text: &str) -> Explained {
    Explained(text.to_owned())
}

fn parse_launch(launch: &Content) -> Result<PortableLaunch, Explained> {
    (launch.read()).map_err(|error| Explained(format!("not a launch: {error}")))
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
