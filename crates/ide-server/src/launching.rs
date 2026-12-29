//! Starting an agent session of the server's own, for a tab or the iPhone: how an agent is launched here, with the
//! model, effort and mode picked last, and what becomes of a start nobody waits for any more.

use std::sync::{Weak, mpsc};
use std::time::Duration;

use ide_core::settings::State;
use ide_server_cloud::catalogue;
use ide_session::choices::{AGENT_CHOICES, AgentChoice};
use ide_session::{PortableLaunch, PortablePath, UserChoices};
use ide_wire::{Refusal, refusal};

use crate::agents::{Agents, Host};
use crate::tabs::Tabs;
use crate::tabs::place::Place;
use crate::work::Work;

/// Where a self-test's home holds its stand-ins.
const STAND_INS: &str = "stand-ins";
/// How long starting an agent may take.
const START: Duration = Duration::from_secs(30);
/// How long a new session's prompt waits for its agent to offer the model and effort picked last.
const OFFER_WAIT: Duration = Duration::from_secs(10);

/// The mode new sessions of `agent` start in, the last one the iPhone switched a session to without a client.
pub(crate) fn remembered_mode(tabs: &Tabs, agent: &str) -> Option<String> {
    tabs.kept().modes.get(&catalogue::key(agent)).cloned()
}

/// The launch of `agent` in `place`; the server's login shell gives the environment and finds the program, as for a
/// remote workspace's session (`PortableLaunch::settle`). An agent over ACP starts as its register entry says.
pub(crate) fn launch(work: &Work, agent: &str, place: &Place) -> Option<PortableLaunch> {
    #[cfg(test)]
    if let Some(mut launch) = work.stand_in(&place.folder) {
        launch.session_id = Some(new_uuid());
        return Some(launch);
    }
    let found = catalogue::agent(agent)?;
    let adapter = matches!(found, ide_session::agents::Agent::Claude)
        .then(|| {
            let env = work.agents().login_environment();
            let adapter = ide_session::prepare::claude_over_acp(&env, &place.folder, place.trusted)?;
            Some(PortablePath::Acp(Box::new(adapter.portable()?)))
        })
        .flatten();
    launch_of(work, (agent, found), place, adapter)
}

/// [`launch`] of `found`, which the caller names `agent`; Claude over its `adapter` where there is one.
fn launch_of(
    work: &Work,
    (agent, found): (&str, ide_session::agents::Agent),
    place: &Place,
    adapter: Option<PortablePath>,
) -> Option<PortableLaunch> {
    let chosen = chosen(work.tabs(), agent);
    let claude = matches!(found, ide_session::agents::Agent::Claude) && adapter.is_none();
    let choices = UserChoices {
        mode: chosen.mode,
        ..UserChoices::default()
    };
    let (path, session_id) = match found {
        ide_session::agents::Agent::Claude if adapter.is_some() => (adapter?, None),
        ide_session::agents::Agent::Claude => (
            PortablePath::Claude {
                program: program("claude"),
                remote_control: None,
                rewind: None,
            },
            Some(new_uuid()),
        ),
        ide_session::agents::Agent::Codex => (
            PortablePath::Codex {
                program: program("codex"),
                shared: false,
            },
            None,
        ),
        ide_session::agents::Agent::OpenCode => (
            PortablePath::OpenCode {
                program: program("opencode"),
            },
            None,
        ),
        ide_session::agents::Agent::Acp(acp) => {
            let env = work.agents().login_environment();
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
        // A checkpoint writes into the repository, which only a trusted folder allows.
        checkpoints: place.trusted,
        there: Some((place.folder.clone(), place.folder.clone())),
        record_traffic: false,
        // Named anew for the thread as the session starts.
        tools: (work.agents().host().upgrade())
            .and_then(|host| host.tools(&ide_thread::ThreadId::new(), &place.folder)),
    })
}

/// The program of an agent, found on the login shell's `PATH` as the session starts; a self-test lays a stand-in into its
/// home, so that no agent of the user runs.
fn program(name: &str) -> std::path::PathBuf {
    std::env::var_os(crate::home::HOME_VAR)
        .map(|home| std::path::Path::new(&home).join(STAND_INS).join(name))
        .filter(|stand_in| stand_in.is_file())
        .unwrap_or_else(|| name.into())
}

/// The model, effort and mode the user picked last for `agent` in the app, with the mode the iPhone last switched a
/// session of it to without a client in place of the app's; the agent's defaults where the app keeps no settings, as on
/// Linux.
fn chosen(tabs: &Tabs, agent: &str) -> AgentChoice {
    let user = (State::load_user().get(&AGENT_CHOICES))
        .remove(&catalogue::key(agent))
        .unwrap_or_default();
    with_mode(user, remembered_mode(tabs, agent))
}

/// The mode new sessions of `agent` begin in; none where that is the agent's own to say.
pub(crate) fn mode_of(tabs: &Tabs, agent: &str) -> Option<String> {
    chosen(tabs, agent).mode
}

fn with_mode(choice: AgentChoice, mode: Option<String>) -> AgentChoice {
    AgentChoice {
        mode: mode.or(choice.mode),
        ..choice
    }
}

/// Puts new session `session` of `agent`, one that lists its settings, on the model and effort the user picked last.
pub(crate) fn choose_for(work: &Work, session: u64, agent: &str) {
    choose(work.agents(), session, chosen(work.tabs(), agent));
}

/// Puts new session `session` of an agent that lists its settings on the model and effort of `choice` once it
/// offers them, as the app does, waiting a while for the first offer so a prompt does not start on the defaults.
fn choose(agents: &Agents, session: u64, choice: AgentChoice) {
    if choice.model.is_none() && choice.effort.is_none() {
        return;
    }
    let (offered, heard) = mpsc::channel();
    agents.choose(session, choice.model, choice.effort, offered);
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

pub(crate) fn start(agents: &Agents, launch: PortableLaunch) -> Launched {
    start_within(agents, launch, START).0
}

/// [`start`] waiting `patience`, with the thread that ends a session that starts too late.
fn start_within(
    agents: &Agents,
    launch: PortableLaunch,
    patience: Duration,
) -> (Launched, Option<std::thread::JoinHandle<()>>) {
    let (sender, receiver) = mpsc::channel();
    agents.start(
        launch,
        Box::new(move |started| {
            let _ = sender.send(started);
        }),
    );
    match receiver.recv_timeout(patience) {
        Ok(started) => (launched(started), None),
        Err(mpsc::RecvTimeoutError::Disconnected) => (Launched::NotStarted(None), None),
        Err(mpsc::RecvTimeoutError::Timeout) => (Launched::Unclear, end_late(agents.host(), receiver)),
    }
}

fn launched(started: Result<u64, Refusal>) -> Launched {
    match started {
        Ok(session) => Launched::Started(session),
        Err(why) if why.is(refusal::NOT_STARTED) => {
            eprintln!("ide-server: a session did not start: {why}");
            Launched::NotStarted(Some(why.reason))
        }
        Err(_) => Launched::NotStarted(None),
    }
}

/// Waits on a thread of its own for the answer of a start nobody waits for any more, and ends the session it started.
fn end_late(
    host: Weak<dyn Host>,
    receiver: mpsc::Receiver<Result<u64, Refusal>>,
) -> Option<std::thread::JoinHandle<()>> {
    let spawned = std::thread::Builder::new()
        .name("server-late-start".into())
        .spawn(move || {
            let Ok(started) = receiver.recv() else { return };
            let (Launched::Started(session), Some(host)) = (launched(started), host.upgrade()) else {
                return;
            };
            let (ended, heard) = mpsc::channel();
            // What the session took over from the disk is the next start's.
            host.agents().abandon(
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

#[cfg(test)]
mod tests;
