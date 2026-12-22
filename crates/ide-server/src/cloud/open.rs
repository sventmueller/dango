//! New agent threads and terminals the iPhone opens: the server opens them as its own tabs, which every client shows
//! (docs/phase-30.md, E437). Nothing starts in a folder the user does not trust (E22), and a remote workspace's work
//! runs on its machine.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use ide_companion::Detail;
use ide_core::settings::{AgentChoice, State, remembered};
use ide_session::{Command, PortableLaunch, PortablePath, Prompt, UserChoices};
use ide_wire::{Content, Opening, Reply, refusal};
use splat_i18n::t;

use super::commands::{By, Handled, refused, tail};
use super::snapshot::workspace_of;
use super::state::{self, Agent, Ids};
use crate::bridge::Identity;
use crate::hub::Hub;
use crate::tabs::serve::NotOpened;

/// How long starting an agent may take.
const START: Duration = Duration::from_secs(30);
/// How long a new session's prompt waits for its agent to offer the model and effort picked last (E420).
const OFFER_WAIT: Duration = Duration::from_secs(10);

/// The folder of the workspace the iPhone knows as `workspace` and whether new work may start there.
pub(crate) struct Place {
    pub(crate) folder: PathBuf,
    pub(crate) trusted: bool,
    runs: bool,
}

impl Place {
    /// Whether new work may start there.
    pub(crate) fn runs(&self) -> bool {
        self.runs
    }

    /// The place of `folder`, which runs new work only where it is trusted, for tests.
    #[cfg(test)]
    pub(crate) fn for_test(folder: &std::path::Path, trusted: bool) -> Place {
        Place {
            folder: folder.to_path_buf(),
            trusted,
            runs: trusted,
        }
    }
}

/// The place of `workspace`, a kept one, where new work starts as [`crate::tabs::Workspace::runs`] says; a remote
/// workspace's runs on its own machine.
pub(crate) fn place_of(workspace: &crate::tabs::Workspace) -> Result<Place, &'static str> {
    if workspace.remote.is_some() {
        return Err(remote_alone());
    }
    Ok(Place {
        runs: workspace.runs(),
        trusted: workspace.trusted,
        folder: workspace.folder.clone(),
    })
}

/// Why the server leaves a remote workspace's copy alone: only `ide-mirror` in the app writes it (E207), and its
/// Git runs on its own machine.
pub(crate) fn remote_alone() -> &'static str {
    t("Ein entfernter Arbeitsbereich startet das nur, wenn Dango auf dem Mac geöffnet ist.")
}

/// Why nothing new starts in a folder, and nothing changes it, before the user trusts it (E22, E478).
pub(crate) fn not_trusted() -> &'static str {
    t("Dem Ordner ist noch nicht vertraut.")
}

pub(crate) fn place(hub: &Hub, identity: &Identity, agents: &[Agent], workspace: &str) -> Result<Place, &'static str> {
    let ids = identity.ids();
    if let Some(kept) = workspace_of(hub, &ids, workspace) {
        return place_of(&kept);
    }
    let folder = folder_of_work(hub, &ids, agents, workspace)
        .ok_or_else(|| t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."))?;
    let trusted = hub.tabs().trusts(&folder);
    Ok(Place {
        folder,
        trusted,
        runs: trusted,
    })
}

/// The folder the iPhone shows as `workspace` only because a terminal or an agent runs in it.
pub(super) fn folder_of_work(hub: &Hub, ids: &Ids, agents: &[Agent], workspace: &str) -> Option<PathBuf> {
    (hub.terminals().list().into_iter().map(|terminal| terminal.cwd))
        .chain(agents.iter().map(|agent| agent.thread.cwd().to_path_buf()))
        .find(|folder| ids.workspace(folder) == workspace)
}

/// A new agent thread the iPhone or the server asks for.
pub(crate) struct NewThread<'a> {
    /// The iPhone's id of the workspace.
    pub(crate) workspace: &'a str,
    pub(crate) agent: &'a str,
    pub(crate) prompt: Option<&'a str>,
    pub(crate) attachments: Vec<ide_thread::Attachment>,
    /// Who asks for it, and the id of the iPhone's command that does, which its tab keeps.
    pub(crate) by: &'a By<'a>,
}

/// The server's tab the iPhone's command `command` opened, while it is there.
pub(crate) fn opened_by(hub: &Hub, command: &str) -> Option<String> {
    hub.tabs().by_key(command)
}

/// Starts a session of `new.agent` in its workspace, sending it its prompt if there is one. The tab is opened under
/// the command's id, so a repeat starts no second one but sends to the first, and it goes again when its agent
/// refused the first prompt for good (C8, F8).
pub(crate) fn agent_with(hub: &Hub, identity: &Identity, agents: &[Agent], new: NewThread<'_>) -> Handled {
    let place = match place(hub, identity, agents, new.workspace) {
        Ok(place) => place,
        Err(why) => return refused(why),
    };
    if !place.runs {
        return refused(not_trusted());
    }
    let opening = Opening::Agent {
        agent: new.agent.to_owned(),
        launch: None,
    };
    let key = new.by.key.map(str::to_owned);
    // Named as its thread will be, so a list tells it from others while nothing runs behind it, as after a restart.
    let title = (new.prompt.map(ide_thread::title_from)).filter(|title| !title.is_empty());
    let opened = match crate::tabs::serve::open_in(hub, &place, opening, (title, None), (key, &new.by.actor)) {
        Ok(opened) => opened,
        Err(NotOpened::Unclear(_)) => return super::commands::unknown(),
        Err(why) => return Handled::Refused(why.reason().to_owned()),
    };
    let Some(session) = opened.session else {
        return refused(t("Der Agent ist auf dem Server nicht gestartet."));
    };
    let text = new.prompt.unwrap_or_default().to_owned();
    if text.trim().is_empty() && new.attachments.is_empty() {
        return Handled::Done;
    }
    let mut prompt = Prompt::new(text.clone());
    prompt.message.attachments = new.attachments;
    // The receipt goes only once the session holds the message (E408).
    let asked = match new.by.key {
        Some(command) => {
            let (weak, key, images) = (
                hub.agents().hub(),
                command.to_owned(),
                prompt.message.attachments.clone(),
            );
            let note = Box::new(move |thread: &ide_thread::Thread| {
                weak.upgrade().is_some_and(|hub| {
                    super::prompt_lines::note_first(&hub, &key, Some(thread), (&text, &images)).is_some()
                })
            });
            state::ask_first(hub, session, prompt, (command, note, &new.by.actor))
        }
        None => state::ask_command(hub, session, &Command::Send(prompt), &new.by.actor),
    };
    match asked {
        state::Asked::Reply(reply) if matches!(*reply, ide_session::Reply::Sent(Ok(_))) => Handled::Done,
        state::Asked::Unknown => super::commands::unknown(),
        // The tab stays: the command finds it by its id when it comes again.
        state::Asked::NotRun(why) if why.passing => Handled::NotRun(why.reason),
        _ => {
            crate::tabs::serve::close(hub, &opened.entry.id, &new.by.actor);
            refused(t("Der Agent ist gestartet, hat die Nachricht aber nicht angenommen."))
        }
    }
}

/// The launch of `agent` in `place`; the server's login shell gives the environment and finds the program, as for a
/// remote workspace's session (`PortableLaunch::settle`). An agent over ACP starts as its register entry says.
pub(crate) fn launch(hub: &Hub, agent: &str, place: &Place) -> Option<PortableLaunch> {
    #[cfg(test)]
    if let Some(mut launch) = hub.companion().stand_in(&place.folder) {
        launch.session_id = Some(new_uuid());
        return Some(launch);
    }
    let found = super::catalogue::agent(agent)?;
    let chosen = chosen(hub, agent);
    let claude = matches!(found, ide_session::agents::Agent::Claude);
    let choices = UserChoices {
        mode: chosen.mode,
        ..UserChoices::default()
    };
    let (path, session_id) = match found {
        ide_session::agents::Agent::Claude => (
            PortablePath::Claude {
                program: "claude".into(),
                remote_control: None,
                rewind: None,
            },
            Some(new_uuid()),
        ),
        ide_session::agents::Agent::Codex => (
            PortablePath::Codex {
                program: "codex".into(),
                shared: false,
            },
            None,
        ),
        ide_session::agents::Agent::OpenCode => (
            PortablePath::OpenCode {
                program: "opencode".into(),
            },
            None,
        ),
        ide_session::agents::Agent::Acp(acp) => {
            let env = hub.agents().login_environment();
            let found = ide_session::prepare::launch_of(&acp, &env, &place.folder, place.trusted)?;
            (PortablePath::Acp(Box::new(found.portable()?)), None)
        }
        _ => return None,
    };
    Some(PortableLaunch {
        path,
        folder: place.folder.clone(),
        env: Vec::new(),
        // Other agents take the model and effort as options of their session, once it lists them (`choose`).
        model: chosen.model.filter(|_| claude),
        effort: chosen.effort.filter(|_| claude),
        resume: None,
        session_id,
        thread: None,
        trusted: place.trusted,
        choices,
        // A checkpoint writes into the repository, which only a trusted folder allows (E22).
        checkpoints: place.trusted,
        there: Some((place.folder.clone(), place.folder.clone())),
        record_traffic: false,
    })
}

/// The model, effort and mode the user picked last for `agent` in the app (E407), with the mode the iPhone last
/// switched a session of it to without a client in place of the app's; the agent's defaults where the app keeps no
/// settings, as on Linux (R154).
fn chosen(hub: &Hub, agent: &str) -> AgentChoice {
    let user = (State::load_user().get(&remembered::AGENT_CHOICES))
        .remove(&super::modes::key(agent))
        .unwrap_or_default();
    with_mode(user, super::modes::remembered(hub, agent))
}

fn with_mode(choice: AgentChoice, mode: Option<String>) -> AgentChoice {
    AgentChoice {
        mode: mode.or(choice.mode),
        ..choice
    }
}

/// Puts new session `session` of `agent`, one that lists its settings, on the model and effort the user picked last.
pub(crate) fn choose_for(hub: &Hub, session: u64, agent: &str) {
    choose(hub, session, chosen(hub, agent));
}

/// Puts new session `session` of an agent that lists its settings on the model and effort of `choice` once it
/// offers them, as the app does, waiting a while for the first offer so a prompt does not start on the defaults.
fn choose(hub: &Hub, session: u64, choice: AgentChoice) {
    if choice.model.is_none() && choice.effort.is_none() {
        return;
    }
    let (offered, heard) = mpsc::channel();
    hub.agents().choose(session, choice.model, choice.effort, offered);
    // Past the wait the choice still applies, once the agent offers it.
    let _ = heard.recv_timeout(OFFER_WAIT);
}

/// How starting an agent session ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Launched {
    Started(u64),
    /// Why, where the agent said.
    NotStarted(Option<String>),
    /// Its answer did not come in time; a session that starts later is ended, as nobody waits for it any more.
    Unclear,
}

/// Starts `launch` on the agents' thread.
pub(crate) fn start(hub: &Hub, launch: &PortableLaunch) -> Launched {
    start_within(hub, launch, START).0
}

/// [`start`] waiting `patience`, with the thread that ends a session that starts too late.
fn start_within(
    hub: &Hub,
    launch: &PortableLaunch,
    patience: Duration,
) -> (Launched, Option<std::thread::JoinHandle<()>>) {
    let Ok(launch) = Content::of(launch) else {
        return (Launched::NotStarted(None), None);
    };
    let (sender, receiver) = mpsc::channel();
    hub.agents().start(
        &launch,
        Box::new(move |reply| {
            let _ = sender.send(reply);
        }),
    );
    match receiver.recv_timeout(patience) {
        Ok(reply) => (launched(&reply), None),
        Err(mpsc::RecvTimeoutError::Disconnected) => (Launched::NotStarted(None), None),
        Err(mpsc::RecvTimeoutError::Timeout) => (Launched::Unclear, end_late(hub.agents().hub(), receiver)),
    }
}

fn launched(reply: &Reply) -> Launched {
    match reply {
        Reply::Started { session } => Launched::Started(*session),
        Reply::Refused(why) if why.is(refusal::NOT_STARTED) => {
            eprintln!("ide-server: a session did not start: {why}");
            Launched::NotStarted(Some(why.reason.clone()))
        }
        _ => Launched::NotStarted(None),
    }
}

/// Waits on a thread of its own for the answer of a start nobody waits for any more, and ends the session it started.
fn end_late(hub: std::sync::Weak<Hub>, receiver: mpsc::Receiver<Reply>) -> Option<std::thread::JoinHandle<()>> {
    let spawned = std::thread::Builder::new()
        .name("server-late-start".into())
        .spawn(move || {
            let Ok(reply) = receiver.recv() else { return };
            let (Launched::Started(session), Some(hub)) = (launched(&reply), hub.upgrade()) else {
                return;
            };
            let (ended, heard) = mpsc::channel();
            // What the session took over from the disk is the next start's.
            hub.agents().abandon(
                session,
                Box::new(move |reply| {
                    let _ = ended.send(reply);
                }),
            );
            let _ = heard.recv_timeout(START);
        });
    match spawned {
        Ok(handle) => Some(handle),
        Err(error) => {
            ide_core::diag::report("server", format!("no thread to end a late start: {error}"));
            None
        }
    }
}

/// A random version 4 UUID, which Claude takes as the id of a new session.
fn new_uuid() -> String {
    let mut bytes = [0u8; 16];
    for (half, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut hasher = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(
            &(ide_thread::ThreadId::new().as_str(), half, std::process::id()),
            &mut hasher,
        );
        chunk.copy_from_slice(&std::hash::Hasher::finish(&hasher).to_le_bytes());
    }
    if let Some(byte) = bytes.get_mut(6) {
        *byte = (*byte & 0x0f) | 0x40;
    }
    if let Some(byte) = bytes.get_mut(8) {
        *byte = (*byte & 0x3f) | 0x80;
    }
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let part = |from: usize, to: usize| hex.get(from..to).unwrap_or_default().to_owned();
    format!(
        "{}-{}-{}-{}-{}",
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32)
    )
}

/// Opens a terminal in `workspace` that runs `command` if there is one, for the iPhone's command `by` names, and
/// answers with its lines.
pub(crate) fn terminal(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    (command, by): (Option<&str>, &By<'_>),
) -> Handled {
    let place = match place(hub, identity, agents, workspace) {
        Ok(place) => place,
        Err(why) => return refused(why),
    };
    if !place.runs {
        return refused(not_trusted());
    }
    let opening = Opening::Terminal { spec: None };
    let key = by.key.map(str::to_owned);
    let opened = match crate::tabs::serve::open_in(hub, &place, opening, (None, None), (key, &by.actor)) {
        Ok(opened) => opened,
        Err(NotOpened::Unclear(_)) => return super::commands::unknown(),
        Err(why) => return Handled::Refused(why.reason().to_owned()),
    };
    let Some(id) = opened.terminal else {
        return refused(t("Das Terminal ist auf dem Server nicht gestartet."));
    };
    if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
        hub.terminals().type_bytes(id, format!("{command}\r").as_bytes());
    }
    let title = opened.entry.title;
    let ids = identity.ids();
    let session = ids.terminal(id);
    let mut lines = tail(hub, &ids, &session).unwrap_or_else(|| ide_companion::TextTail::of(&title, Vec::new(), 1));
    lines.session = Some(session);
    Handled::Detail(Detail::Text(lines))
}

#[cfg(test)]
mod tests;
