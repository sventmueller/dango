//! The checkpoints of a server session for the iPhone, their diffs and restoring one (E249, E250), read from what the
//! session's feed reported and the folder's checkpoint store, while no Mac client shows the session.

use std::sync::mpsc;
use std::time::Duration;

use ide_agent_host::checkpoints::{RestoreError, Store};
use ide_agent_host::diff;
use ide_companion::{Changes, Checkpoint, Detail, Status, relative_path};
use ide_core::explain::{Explain, Explained};
use ide_git::Restore;
use ide_server_agents::agents::Kept;
use ide_server_agents::sessions;
use splat_i18n::{t, tf};

use super::Host;
use super::commands::{Handled, refused};
use super::view;

/// How many of a session's newest checkpoints the iPhone lists, each diffed against the folder now.
const LISTED: usize = 20;
/// How long reading or restoring the checkpoints may take.
const WAIT: Duration = Duration::from_secs(60);

fn no_session() -> Explained {
    Explained(t("Die Sitzung gibt es auf dem Server nicht mehr.").to_owned())
}

fn gone() -> Handled {
    Handled::Refused(no_session().0)
}

fn no_checkpoint() -> Handled {
    refused(t("Den Checkpoint gibt es auf dem Server nicht mehr."))
}

fn store(hub: &dyn Host, kept: &Kept) -> Store {
    Store::new(kept.folder.clone(), hub.agents().git(), None)
}

/// Runs `work` with the checkpoints of `kept`'s folder and waits for its result.
fn read<R: Send + 'static>(
    hub: &dyn Host,
    kept: &Kept,
    work: impl FnOnce(&ide_git::Checkpoints) -> ide_git::Result<R> + Send + 'static,
) -> Result<R, Explained> {
    let (tell, heard) = mpsc::channel();
    store(hub, kept).read(work, move |read| {
        let _ = tell.send(read);
    });
    heard
        .recv_timeout(WAIT)
        .unwrap_or_else(|_| Err(Explained(t("Git hat nicht rechtzeitig geantwortet.").to_owned())))
}

/// The HEAD commit of `kept`'s folder, `""` before the first commit or outside a repository.
fn head(hub: &dyn Host, kept: &Kept) -> Result<String, Explained> {
    let git = (hub.agents().git().git()).ok_or_else(|| Explained::of(&ide_git::Error::GitMissing))?;
    let head = match git.discover(&kept.folder, ide_git::Policy::Untrusted) {
        Ok(repo) => repo.head().map_err(|why| Explained::of(&why))?,
        Err(ide_git::Error::NotARepository { .. }) => None,
        Err(why) => return Err(Explained::of(&why)),
    };
    Ok(head.map(|commit| commit.to_string()).unwrap_or_default())
}

/// What the server keeps of session `id`'s checkpoints; the ones in git when it heard of none, as after a restart of
/// the server, which resumed the session under the same thread. Fails where there is no such session or git's cannot be
/// read.
fn kept(hub: &dyn Host, id: u64) -> Result<Kept, Explained> {
    let mut kept = sessions::checkpoints(hub.agents(), id).ok_or_else(no_session)?;
    if kept.checkpoints.is_empty()
        && let Some(thread) = kept.thread.clone()
    {
        let stored = read(hub, &kept, move |store| {
            store.list(Some(&ide_git::CheckpointThread::new(thread)?))
        });
        let mut stored = stored?;
        stored.sort_by_key(|checkpoint| std::cmp::Reverse(checkpoint.number));
        kept.checkpoints = stored;
    }
    Ok(kept)
}

/// The newest checkpoints of session `id` with the files each changed since.
pub(crate) fn changes(hub: &dyn Host, id: u64) -> Handled {
    let kept = match kept(hub, id) {
        Ok(kept) => kept,
        Err(why) => return Handled::Refused(why.0),
    };
    let listed: Vec<ide_git::Checkpoint> = kept.checkpoints.iter().take(LISTED).cloned().collect();
    let read = read(hub, &kept, move |store| {
        let mut checkpoints = Vec::new();
        for checkpoint in &listed {
            checkpoints.push(Checkpoint {
                id: checkpoint.number.to_string(),
                title: checkpoint.label.clone(),
                at: None,
                files: store.diff(checkpoint)?.iter().map(diff::change_of).collect(),
            });
        }
        Ok(checkpoints)
    });
    match read.and_then(|checkpoints| Ok((checkpoints, head(hub, &kept)?))) {
        Ok((checkpoints, head)) => Handled::Detail(Detail::Changes(Changes {
            reason: checkpoints
                .is_empty()
                .then(|| t("Der Thread hat noch keine Checkpoints.").to_owned()),
            checkpoints,
            head,
        })),
        Err(why) => Handled::Refused(why.0),
    }
}

fn checkpoint_of(kept: &Kept, id: &str) -> Option<ide_git::Checkpoint> {
    (kept.checkpoints.iter())
        .find(|checkpoint| checkpoint.number.to_string() == id)
        .cloned()
}

pub(crate) fn diff(hub: &dyn Host, id: u64, checkpoint: &str, file: &str) -> Handled {
    let kept = match kept(hub, id) {
        Ok(kept) => kept,
        Err(why) => return Handled::Refused(why.0),
    };
    let Some(checkpoint) = checkpoint_of(&kept, checkpoint) else {
        return no_checkpoint();
    };
    let Some(path) = relative_path(file).filter(|path| !path.is_empty()) else {
        return refused(t("Der Pfad liegt außerhalb des Projekts."));
    };
    let read = read(hub, &kept, move |store| {
        let diffs = store.diff(&checkpoint)?;
        let found = diffs.iter().find(|found| diff::path_of(found) == path);
        Ok(diff::view(&path, found))
    });
    match read {
        Ok(shown) => Handled::Detail(Detail::Diff(shown)),
        Err(why) => Handled::Refused(why.0),
    }
}

/// Brings checkpoint `checkpoint` of session `id` back, refused while the agent works, when HEAD is no longer `head`
/// or when the user changed files since; without a client nobody keeps unsaved buffers to hand back.
pub(crate) fn restore(hub: &dyn Host, id: u64, checkpoint: &str, head_seen: &str) -> Handled {
    let Some(agent) = sessions::agent(hub.agents(), id) else {
        return gone();
    };
    if view::status(&agent.thread) != Status::Idle {
        return refused(t("Der Agent arbeitet noch. Setze zurück, wenn er fertig ist."));
    }
    let kept = match kept(hub, id) {
        Ok(kept) => kept,
        Err(why) => return Handled::Refused(why.0),
    };
    let Some(checkpoint) = checkpoint_of(&kept, checkpoint) else {
        return no_checkpoint();
    };
    match head(hub, &kept) {
        Ok(head) if head == head_seen => {}
        Ok(_) => return refused(t("Der Stand hat sich auf dem Server geändert. Bitte neu laden.")),
        Err(why) => return Handled::Refused(why.0),
    }
    let (tell, heard) = mpsc::channel();
    store(hub, &kept).restore(checkpoint, ide_git::RestoreOptions::default(), move |restored| {
        let _ = tell.send(restored);
    });
    match heard.recv_timeout(WAIT) {
        Ok(Ok(Restore::Restored(_))) => Handled::Done,
        Ok(Ok(Restore::UserChanges(files))) => Handled::Refused(tf(
            "Du hast seitdem {} Dateien selbst geändert. Setze auf dem Mac zurück, um sie zu behalten oder zu überschreiben.",
            &[&files.len().to_string()],
        )),
        Ok(Err(error)) => Handled::Refused(explain(&error)),
        Err(_) => refused(t("Git hat nicht rechtzeitig geantwortet.")),
    }
}

fn explain(error: &RestoreError) -> String {
    error.explain()
}

#[cfg(test)]
mod tests;
