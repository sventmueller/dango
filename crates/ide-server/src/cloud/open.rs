//! New agent threads and terminals the iPhone opens in a workspace no Mac client has open: the server starts them
//! itself and keeps them as pending tabs, which the next client to connect opens in the workspace's window (stage 5).
//! Nothing starts in a folder the user does not trust (E22), and a remote workspace's work runs on its machine.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use ide_companion::{Backing, Detail, Device, Kind};
use ide_session::{Command, LaunchError, PortableLaunch, PortablePath, Prompt, UserChoices};
use ide_wire::{Event, Reply, TerminalProgram, TerminalSpec};
use splat_i18n::t;

use super::carry::{Handled, refused, tail};
use super::snapshot::workspace_of;
use super::state::{self, Agent};
use crate::bridge::Identity;
use crate::hub::Hub;
use crate::tabs::Tab;

/// How long starting an agent may take.
const START: Duration = Duration::from_secs(30);

/// The folder of the workspace the iPhone knows as `workspace` and whether new work may start there.
pub(crate) struct Place {
    pub(crate) folder: PathBuf,
    pub(crate) trusted: bool,
    runs: bool,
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

/// Starts a session of `agent` in `workspace`, sending it `prompt` if there is one.
pub(crate) fn agent(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    agent: &str,
    prompt: Option<&str>,
) -> Handled {
    agent_with(hub, identity, agents, workspace, agent, prompt, Vec::new())
}

/// Starts a session of `agent` in `workspace`, sending it `prompt` with `attachments` if there is a prompt.
pub(crate) fn agent_with(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    agent: &str,
    prompt: Option<&str>,
    attachments: Vec<ide_thread::Attachment>,
) -> Handled {
    let place = match place(hub, identity, agents, workspace) {
        Ok(place) => place,
        Err(why) => return refused(why),
    };
    if !place.runs {
        return refused(t("Dem Ordner ist auf dem Mac noch nicht vertraut."));
    }
    let Some(launch) = launch(hub, agent, &place) else {
        return refused(t("Dieser Agent ist auf dem Server nicht installiert."));
    };
    let conversation = launch.session_id.clone().unwrap_or_default();
    let Some(session) = start(hub, &launch) else {
        return refused(t("Der Agent ist auf dem Server nicht gestartet."));
    };
    let title = super::catalogue::name(agent);
    let tab = Tab::pending(
        Kind::Agent,
        &title,
        Backing::Agent(conversation),
        Some(agent.to_owned()),
        Some(session),
    );
    hub.tabs().opened(&place.folder, tab);
    hub.broadcast(&Event::TabsPending);
    if let Some(prompt) = prompt.filter(|prompt| !prompt.trim().is_empty()) {
        let mut prompt = Prompt::new(prompt.to_owned());
        prompt.message.attachments = attachments;
        let sent = state::command(hub, session, &Command::Send(prompt));
        if !matches!(sent, Some(ide_session::Reply::Sent(Ok(_)))) {
            return refused(t("Der Agent ist gestartet, hat die Nachricht aber nicht angenommen."));
        }
    }
    Handled::Done
}

/// The launch of `agent` in `place`; the server's login shell gives the environment and finds the program, as for a
/// remote workspace's session (`PortableLaunch::settle`). An agent over ACP starts as its register entry says.
fn launch(hub: &Hub, agent: &str, place: &Place) -> Option<PortableLaunch> {
    let (path, session_id) = match super::catalogue::agent(agent)? {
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
        model: None,
        effort: None,
        resume: None,
        session_id,
        thread: None,
        trusted: place.trusted,
        choices: UserChoices::default(),
        // A checkpoint writes into the repository, which only a trusted folder allows (E22).
        checkpoints: place.trusted,
        there: Some((place.folder.clone(), place.folder.clone())),
        record_traffic: false,
    })
}

/// Starts `launch` on the agents' thread; the session's number, `None` when it did not start.
fn start(hub: &Hub, launch: &PortableLaunch) -> Option<u64> {
    let json = serde_json::to_string(launch).ok()?;
    let (sender, receiver) = mpsc::channel();
    hub.agents().start(
        json,
        Box::new(move |reply| {
            let _ = sender.send(reply);
        }),
    );
    let Ok(Reply::Answer(Some(text))) = receiver.recv_timeout(START) else {
        return None;
    };
    match serde_json::from_str::<Result<u64, LaunchError>>(&text).ok()? {
        Ok(session) => Some(session),
        Err(error) => {
            eprintln!("ide-server: a session for the iPhone did not start: {error:?}");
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

/// Opens a terminal in `workspace` that runs `command` if there is one, and answers with its lines.
pub(crate) fn terminal(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    command: Option<&str>,
) -> Handled {
    let place = match place(hub, identity, agents, workspace) {
        Ok(place) => place,
        Err(why) => return refused(why),
    };
    if !place.runs {
        return refused(t("Dem Ordner ist auf dem Mac noch nicht vertraut."));
    }
    let shell = ide_core::shell_env::user_shell();
    let spec = TerminalSpec {
        program: TerminalProgram::LoginShell(shell.clone()),
        cwd: place.folder.clone(),
        columns: 100,
        rows: 30,
        env: Vec::new(),
        shell_integration: true,
        ssh_integration: false,
        scrollback: 10_000,
        name: None,
    };
    let Ok(id) = hub.terminals().open(spec) else {
        return refused(t("Das Terminal ist auf dem Server nicht gestartet."));
    };
    if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
        hub.terminals().type_bytes(id, format!("{command}\r").as_bytes());
    }
    let title = shell
        .file_name()
        .map_or_else(|| "shell".to_owned(), |name| name.to_string_lossy().into_owned());
    hub.tabs().opened(
        &place.folder,
        Tab::pending(Kind::Terminal, &title, Backing::Terminal(id), None, None),
    );
    hub.broadcast(&Event::TabsPending);
    let ids = identity.ids();
    let session = ids.terminal(id);
    let mut lines = tail(hub, &ids, &session).unwrap_or_else(|| ide_companion::TextTail::of(&title, Vec::new(), 1));
    lines.session = Some(session);
    Handled::Detail(Detail::Text(lines))
}

#[cfg(test)]
mod tests;
