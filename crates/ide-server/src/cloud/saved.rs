//! The conversation of a Claude tab only its client shows, or one of the server's own tabs, whose session the server
//! does not run until it is resumed, as after the server restarted: read from the transcript Claude Code saved, as the client shows it
//! meanwhile, and read again only when the transcript changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use ide_companion::{Backing, Kind, fit};
use ide_core::LockRepairing;
use ide_thread::{Thread, ThreadId, Update};

use super::Host;
use super::ids::Ids;
use super::{snapshot, view};
use crate::sessions::Agent;
use crate::tabs::{Tab, Workspace};

/// The thread record of each such session as last built, by the session's id.
#[derive(Default)]
pub(crate) struct Saved {
    built: Mutex<HashMap<String, Built>>,
}

struct Built {
    transcript: Stamp,
    json: String,
}

/// A transcript as it was read: where it lies, its length and its time of change.
#[derive(PartialEq, Eq)]
struct Stamp {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
}

impl Stamp {
    fn of(path: PathBuf) -> Option<Stamp> {
        let meta = std::fs::metadata(&path).ok()?;
        Some(Stamp {
            len: meta.len(),
            modified: meta.modified().ok()?,
            path,
        })
    }
}

/// A Claude tab a client shows without a session of the server behind it.
struct Waiting<'a> {
    /// The id the iPhone was first shown its thread by (E404).
    session: String,
    /// The id of the client's tab.
    natural: String,
    workspace: &'a Workspace,
    tab: &'a Tab,
    conversation: &'a str,
}

impl Saved {
    /// The thread record's JSON of session `session`, if it is a Claude tab whose transcript the server can read.
    pub(crate) fn thread(&self, hub: &dyn Host, ids: &Ids, agents: &[Agent], session: &str) -> Option<String> {
        let kept = hub.tabs().kept();
        let waiting = waiting(hub, &kept.workspaces, ids, agents)
            .find(|waiting| waiting.session == session || waiting.natural == session)?;
        self.built(&hub.agents().login_environment(), ids, &waiting)
    }

    /// The whole thread of the Claude tab the iPhone knows as `session` from its transcript, while no session runs it,
    /// as a reconcile counts its lines (C4, F6); `None` where there is no such tab or transcript.
    pub(crate) fn whole(
        hub: &dyn Host,
        ids: &Ids,
        agents: &[Agent],
        session: &str,
    ) -> Option<(Thread, ide_companion::ThreadView)> {
        let kept = hub.tabs().kept();
        let waiting = waiting(hub, &kept.workspaces, ids, agents)
            .find(|waiting| waiting.session == session || waiting.natural == session)?;
        let env = hub.agents().login_environment();
        let path = ide_session::history::transcript(&env, &waiting.workspace.folder, waiting.conversation)?;
        let thread = rebuilt(&waiting, &path)?;
        let shown = shown(ids, &waiting, &thread);
        Some((thread, shown))
    }

    /// The thread records' JSON of every Claude tab whose transcript the server can read, by session.
    pub(crate) fn threads(&self, hub: &dyn Host, ids: &Ids, agents: &[Agent]) -> Vec<(String, String)> {
        let kept = hub.tabs().kept();
        let waiting: Vec<Waiting<'_>> = waiting(hub, &kept.workspaces, ids, agents).collect();
        let env = if waiting.is_empty() {
            Vec::new()
        } else {
            hub.agents().login_environment()
        };
        self.all(&env, ids, &waiting)
    }

    fn all(&self, env: &[(String, String)], ids: &Ids, waiting: &[Waiting<'_>]) -> Vec<(String, String)> {
        let found: Vec<(String, String)> = (waiting.iter())
            .filter_map(|waiting| Some((waiting.session.clone(), self.built(env, ids, waiting)?)))
            .collect();
        self.built
            .lock_or_reset("saved thread records")
            .retain(|session, _| found.iter().any(|(known, _)| known == session));
        found
    }

    /// The record of `waiting` from its transcript, which Claude Code keeps where the login shell's `env` says.
    fn built(&self, env: &[(String, String)], ids: &Ids, waiting: &Waiting<'_>) -> Option<String> {
        let path = ide_session::history::transcript(env, &waiting.workspace.folder, waiting.conversation)?;
        let stamp = Stamp::of(path)?;
        if let Some(built) = self.built.lock_or_reset("saved thread records").get(&waiting.session)
            && built.transcript == stamp
        {
            return Some(built.json.clone());
        }
        let json = build(ids, waiting, &stamp.path)?;
        self.built.lock_or_reset("saved thread records").insert(
            waiting.session.clone(),
            Built {
                transcript: stamp,
                json: json.clone(),
            },
        );
        Some(json)
    }
}

/// The Claude tabs of `workspaces` a client shows that no session of `agents` backs, with the id the snapshot gives
/// them; a remote workspace's transcript lies on its own machine.
fn waiting<'a>(
    hub: &'a dyn Host,
    workspaces: &'a [Workspace],
    ids: &'a Ids,
    agents: &'a [Agent],
) -> impl Iterator<Item = Waiting<'a>> {
    (workspaces.iter())
        .filter(|workspace| workspace.remote.is_none())
        .flat_map(|workspace| workspace.tabs.iter().map(move |tab| (workspace, tab)))
        .filter_map(move |(workspace, tab)| {
            let Backing::Agent(conversation) = &tab.backing else {
                return None;
            };
            let claude = tab
                .agent
                .as_deref()
                .is_none_or(|agent| agent == ide_session::agents::CLAUDE);
            if tab.kind != Kind::Agent || !claude || conversation.is_empty() || snapshot::runs(agents, tab) {
                return None;
            }
            let (session, natural) = match &tab.client {
                Some(client) if workspace.live.is_some() => (
                    super::names::of_client_tab(hub, ids, tab, &client.client),
                    ids.client(&client.client),
                ),
                // A tab of the server's own while nothing runs behind it (docs/phase-30.md, E442).
                _ if tab.kept() => (super::names::of_kept_tab(hub, ids, tab), ids.tab(&tab.id)),
                _ => return None,
            };
            Some(Waiting {
                session,
                natural,
                workspace,
                tab,
                conversation,
            })
        })
}

fn build(ids: &Ids, waiting: &Waiting<'_>, transcript: &Path) -> Option<String> {
    let mut shown = view_of(ids, waiting, transcript)?;
    Some(fit(&mut shown, super::revisions::FIT_BYTES))
}

/// The whole thread of `waiting` as its `transcript` holds it.
fn view_of(ids: &Ids, waiting: &Waiting<'_>, transcript: &Path) -> Option<ide_companion::ThreadView> {
    Some(shown(ids, waiting, &rebuilt(waiting, transcript)?))
}

/// The thread of `waiting` rebuilt from its `transcript`.
fn rebuilt(waiting: &Waiting<'_>, transcript: &Path) -> Option<Thread> {
    let mut thread = rebuild(waiting.conversation, &waiting.workspace.folder, transcript)?;
    if thread.title().is_empty() {
        let _ = thread.apply(Update::Title(waiting.tab.title.clone()));
    }
    Some(thread)
}

/// The thread of conversation `conversation` in `folder` as its `transcript` holds it.
fn rebuild(conversation: &str, folder: &Path, transcript: &Path) -> Option<Thread> {
    let fresh = Thread::new(ThreadId::from(conversation), ide_session::agents::CLAUDE, folder);
    match ide_session::history::rebuild(fresh, transcript) {
        Ok(thread) => Some(thread),
        Err(error) => {
            ide_core::diag::report("reading a session's transcript for the iPhone", error);
            None
        }
    }
}

/// The whole conversation running agent session `agent` resumed, as its transcript holds it with the lines of earlier
/// runs its live thread lacks, as a reconcile after a restart counts them; `None` without a conversation or transcript.
pub(crate) fn transcript_of(hub: &dyn Host, agent: &Agent) -> Option<Thread> {
    let conversation = agent.thread.session()?;
    let folder = agent.thread.cwd();
    let path = ide_session::history::transcript(&hub.agents().login_environment(), folder, conversation)?;
    rebuild(conversation, folder, &path)
}

fn shown(ids: &Ids, waiting: &Waiting<'_>, thread: &Thread) -> ide_companion::ThreadView {
    let mut shown = view::view(&waiting.session, &ids.workspace(&waiting.workspace.folder), thread);
    super::settings::current(thread).fill(&mut shown);
    shown
}

#[cfg(test)]
mod tests;
