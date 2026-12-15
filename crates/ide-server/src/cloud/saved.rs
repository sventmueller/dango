//! The conversation of a Claude tab only its client shows, whose session the server does not run until the client
//! resumes it, as after the server restarted: read from the transcript Claude Code saved, as the client shows it
//! meanwhile, and read again only when the transcript changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use ide_companion::{Backing, Kind, THREAD_BYTES, fit};
use ide_core::LockRepairing;
use ide_thread::{Thread, ThreadId, Update};

use super::state::{Agent, Ids};
use super::{snapshot, view};
use crate::hub::Hub;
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
    session: String,
    workspace: &'a Workspace,
    tab: &'a Tab,
    conversation: &'a str,
}

impl Saved {
    /// The thread record's JSON of session `session`, if it is a Claude tab whose transcript the server can read.
    pub(crate) fn thread(&self, hub: &Hub, ids: &Ids, agents: &[Agent], session: &str) -> Option<String> {
        let kept = hub.tabs().kept();
        let waiting = waiting(&kept.workspaces, ids, agents).find(|waiting| waiting.session == session)?;
        self.built(&hub.agents().login_environment(), ids, &waiting)
    }

    /// The thread records' JSON of every Claude tab whose transcript the server can read, by session.
    pub(crate) fn threads(&self, hub: &Hub, ids: &Ids, agents: &[Agent]) -> Vec<(String, String)> {
        let kept = hub.tabs().kept();
        let waiting: Vec<Waiting<'_>> = waiting(&kept.workspaces, ids, agents).collect();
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
fn waiting<'a>(workspaces: &'a [Workspace], ids: &'a Ids, agents: &'a [Agent]) -> impl Iterator<Item = Waiting<'a>> {
    (workspaces.iter())
        .filter(|workspace| workspace.live.is_some() && workspace.remote.is_none())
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
            Some(Waiting {
                session: ids.client(&tab.client.as_ref()?.client),
                workspace,
                tab,
                conversation,
            })
        })
}

fn build(ids: &Ids, waiting: &Waiting<'_>, transcript: &Path) -> Option<String> {
    let folder = &waiting.workspace.folder;
    let fresh = Thread::new(
        ThreadId::from(waiting.conversation),
        ide_session::agents::CLAUDE,
        folder,
    );
    let mut thread = match ide_session::history::rebuild(fresh, transcript) {
        Ok(thread) => thread,
        Err(error) => {
            ide_core::diag::report("reading a waiting session's transcript for the iPhone", error);
            return None;
        }
    };
    if thread.title().is_empty() {
        let _ = thread.apply(Update::Title(waiting.tab.title.clone()));
    }
    let mut shown = view::view(&waiting.session, &ids.workspace(folder), &thread);
    Some(fit(&mut shown, THREAD_BYTES))
}

#[cfg(test)]
mod tests;
