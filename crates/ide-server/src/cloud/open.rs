//! New agent threads and terminals the iPhone opens: the server opens them as its own tabs, which every client shows
//! (docs/phase-30.md, E437); a client older than protocol 4 opens them as pending tabs in the workspace's window
//! (stage 5). Nothing starts in a folder the user does not trust (E22), and a remote workspace's work runs on its
//! machine.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use ide_companion::{Detail, Device};
use ide_core::settings::{AgentChoice, State, remembered};
use ide_session::{Command, LaunchError, PortableLaunch, PortablePath, Prompt, UserChoices};
use ide_wire::{Opening, Reply};
use splat_i18n::t;

use super::carry::{Handled, refused, tail};
use super::snapshot::workspace_of;
use super::state::{self, Agent};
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

/// The place of `workspace`, a kept one: new work starts in a trusted folder, in an untrusted one where the client lets
/// it, and on Linux; a remote workspace's runs on its own machine.
pub(crate) fn place_of(hub: &Hub, workspace: &crate::tabs::Workspace) -> Result<Place, &'static str> {
    if workspace.remote.is_some() {
        return Err(remote_alone());
    }
    let linux = hub.companion().identity().device == Device::Linux;
    Ok(Place {
        runs: workspace.trusted || workspace.runs_untrusted || linux,
        trusted: workspace.trusted,
        folder: workspace.folder.clone(),
    })
}

/// Why the server leaves a remote workspace's copy alone: only `ide-mirror` in the app writes it (E207), and its
/// Git runs on its own machine.
pub(crate) fn remote_alone() -> &'static str {
    t("Ein entfernter Arbeitsbereich startet das nur, wenn Dango auf dem Mac geöffnet ist.")
}

pub(crate) fn place(hub: &Hub, identity: &Identity, agents: &[Agent], workspace: &str) -> Result<Place, &'static str> {
    let ids = identity.ids();
    if let Some(kept) = workspace_of(hub, &ids, workspace) {
        if kept.remote.is_some() {
            return Err(remote_alone());
        }
        return Ok(Place {
            runs: kept.trusted || kept.runs_untrusted || identity.device == Device::Linux,
            trusted: kept.trusted,
            folder: kept.folder,
        });
    }
    let folders = (hub.terminals().list().into_iter().map(|terminal| terminal.cwd))
        .chain(agents.iter().map(|agent| agent.thread.cwd().to_path_buf()));
    for folder in folders {
        if ids.workspace(&folder) == workspace {
            return Ok(Place {
                folder,
                trusted: false,
                runs: identity.device == Device::Linux,
            });
        }
    }
    Err(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."))
}

/// A new agent thread the iPhone or the server asks for.
pub(crate) struct NewThread<'a> {
    /// The iPhone's id of the workspace.
    pub(crate) workspace: &'a str,
    pub(crate) agent: &'a str,
    pub(crate) prompt: Option<&'a str>,
    pub(crate) attachments: Vec<ide_thread::Attachment>,
    /// The id of the iPhone's command that asks for it, which its tab keeps.
    pub(crate) key: Option<&'a str>,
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
        return refused(t("Dem Ordner ist auf dem Mac noch nicht vertraut."));
    }
    let opening = Opening::Agent {
        agent: new.agent.to_owned(),
        launch: None,
    };
    let key = new.key.map(str::to_owned);
    let opened = match crate::tabs::serve::open_in(hub, &place, opening, (None, None), key) {
        Ok(opened) => opened,
        Err(NotOpened::Unclear(_)) => return super::carry::unknown(),
        Err(why) => return Handled::Refused(why.reason().to_owned()),
    };
    let Some(session) = opened.session else {
        return refused(t("Der Agent ist auf dem Server nicht gestartet."));
    };
    let Some(prompt) = new.prompt.filter(|prompt| !prompt.trim().is_empty()) else {
        return Handled::Done;
    };
    if let Some(command) = new.key {
        let thread = match state::command(hub, session, &Command::Thread) {
            Some(ide_session::Reply::Thread(thread)) => Some(thread),
            _ => None,
        };
        if super::prompted::note_first(hub, command, thread.as_deref(), (prompt, &new.attachments)).is_none() {
            return Handled::NotRun(super::once::unkept());
        }
    }
    let mut prompt = Prompt::new(prompt.to_owned());
    prompt.message.attachments = new.attachments;
    // The receipt goes only once the session holds the message (E408).
    match state::ask_command(hub, session, &Command::Send(prompt)) {
        state::Asked::Reply(reply) if matches!(*reply, ide_session::Reply::Sent(Ok(_))) => Handled::Done,
        state::Asked::Unknown => super::carry::unknown(),
        _ => {
            crate::tabs::serve::close(hub, &opened.entry.id);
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
    let Ok(json) = serde_json::to_string(launch) else {
        return (Launched::NotStarted(None), None);
    };
    let (sender, receiver) = mpsc::channel();
    hub.agents().start(
        json,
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
    let Reply::Answer(Some(text)) = reply else {
        return Launched::NotStarted(None);
    };
    match serde_json::from_str::<Result<u64, LaunchError>>(text) {
        Ok(Ok(session)) => Launched::Started(session),
        Ok(Err(error)) => {
            eprintln!("ide-server: a session did not start: {error:?}");
            Launched::NotStarted(Some(error.to_string()))
        }
        Err(_) => Launched::NotStarted(None),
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
            hub.agents().end(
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

/// Opens a terminal in `workspace` that runs `command` if there is one, under the id `key` of the iPhone's command
/// that asks for it, and answers with its lines.
pub(crate) fn terminal(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    (command, key): (Option<&str>, Option<&str>),
) -> Handled {
    let place = match place(hub, identity, agents, workspace) {
        Ok(place) => place,
        Err(why) => return refused(why),
    };
    if !place.runs {
        return refused(t("Dem Ordner ist auf dem Mac noch nicht vertraut."));
    }
    let opening = Opening::Terminal { spec: None };
    let opened = match crate::tabs::serve::open_in(hub, &place, opening, (None, None), key.map(str::to_owned)) {
        Ok(opened) => opened,
        Err(NotOpened::Unclear(_)) => return super::carry::unknown(),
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
