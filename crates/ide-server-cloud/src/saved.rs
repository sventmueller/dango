//! The conversation of a Claude tab only its client shows, or one of the server's own tabs, whose session the server
//! does not run until it is resumed, as after the server restarted: read from the transcript Claude Code saved, as the client shows it
//! meanwhile, and read again only when the transcript changed.

use std::path::Path;

use ide_companion::viewers::Want;
use ide_companion::{Backing, Kind, fit};
use ide_server_agents::sessions::Agent;
use ide_server_tabs::{Tab, Workspace};
use ide_thread::{Thread, ThreadId, Update};

use super::Host;
use super::companion::Saved;
use super::ids::Ids;
use super::{behind, view};

/// A Claude tab a client shows without a session of the server behind it.
struct Waiting<'a> {
    /// The id the iPhone was first shown its thread by.
    session: String,
    /// The id of the client's tab.
    natural: String,
    workspace: &'a Workspace,
    tab: &'a Tab,
    conversation: &'a str,
}

/// The thread record's JSON of session `session`, if it is a Claude tab whose transcript the server can read.
pub(crate) fn thread(hub: &dyn Host, ids: &Ids, agents: &[Agent], session: &str) -> Option<String> {
    let kept = hub.tabs().kept();
    let waiting = waiting(hub, &kept.workspaces, ids, agents)
        .find(|waiting| waiting.session == session || waiting.natural == session)?;
    built(
        hub.companion().saved(),
        &hub.agents().login_environment(),
        ids,
        &waiting,
    )
}

/// The whole thread of the Claude tab the iPhone knows as `session` from its transcript, while no session runs it,
/// as a reconcile counts its lines; `None` where there is no such tab or transcript.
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

/// The Claude tabs no session runs, by session, with the thread record's JSON of those `want` includes whose transcript
/// the server can read.
pub(crate) fn threads(hub: &dyn Host, ids: &Ids, agents: &[Agent], want: &Want) -> Vec<(String, Option<String>)> {
    let kept = hub.tabs().kept();
    let waiting: Vec<Waiting<'_>> = waiting(hub, &kept.workspaces, ids, agents).collect();
    let env = if waiting.is_empty() {
        ide_process::login_env::Variables::default()
    } else {
        hub.agents().login_environment()
    };
    all(hub.companion().saved(), &env, ids, &waiting, want)
}

fn all(
    saved: &Saved,
    env: &[(String, String)],
    ids: &Ids,
    waiting: &[Waiting<'_>],
    want: &Want,
) -> Vec<(String, Option<String>)> {
    let found: Vec<(String, Option<String>)> = (waiting.iter())
        .filter_map(|waiting| {
            let session = waiting.session.clone();
            if !want.includes(&session) {
                return Some((session, None));
            }
            Some((session, Some(built(saved, env, ids, waiting)?)))
        })
        .collect();
    saved.retain(|session| found.iter().any(|(known, _)| known == session));
    found
}

/// The record of `waiting` from its transcript, which Claude Code keeps where the login shell's `env` says.
fn built(saved: &Saved, env: &[(String, String)], ids: &Ids, waiting: &Waiting<'_>) -> Option<String> {
    let path = ide_session::history::transcript(env, &waiting.workspace.folder, waiting.conversation)?;
    saved.built(&waiting.session, path, |transcript| build(ids, waiting, transcript))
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
            if tab.kind != Kind::Agent || !claude || conversation.is_empty() || behind::runs(agents, tab) {
                return None;
            }
            let (session, natural) = match &tab.client {
                Some(client) if workspace.live.is_some() => (
                    super::names::of_client_tab(hub, ids, tab, &client.client),
                    ids.client(&client.client),
                ),
                // A tab of the server's own while nothing runs behind it.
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
    Some(fit(&mut shown, super::companion::FIT_BYTES))
}

fn view_of(ids: &Ids, waiting: &Waiting<'_>, transcript: &Path) -> Option<ide_companion::ThreadView> {
    Some(shown(ids, waiting, &rebuilt(waiting, transcript)?))
}

fn rebuilt(waiting: &Waiting<'_>, transcript: &Path) -> Option<Thread> {
    let mut thread = rebuild(waiting.conversation, &waiting.workspace.folder, transcript)?;
    if thread.title().is_empty() {
        let _ = thread.apply(Update::Title(waiting.tab.title.clone()));
    }
    Some(thread)
}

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
