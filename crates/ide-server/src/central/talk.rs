//! The conversation with the central agent as the user's app reads and carries it on.

use std::sync::Arc;

use ide_central::history::PAGE;
use ide_central::wire::{Entries, Said, SaidFile, Talk};
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use super::kept::{self, Kept};
use super::{attached, turn, work};
use crate::automation_book::now;
use crate::hub::Hub;

/// The most characters the user may say at once.
const SAID: usize = 100_000;

/// What a client that knows `since` lacks.
pub(super) fn read(hub: &Hub, since: Option<u64>) -> Result<Talk, Refusal> {
    work::follow(hub);
    let works = hub.central().talking.running().is_some();
    kept::with(hub, |kept| {
        let (changed, whole) = kept.history.since(since)?;
        Ok(Talk {
            revision: kept.history.revision(),
            whole,
            entries: changed.entries,
            earlier: changed.earlier,
            works,
            operator: kept.sources.chosen().operator.clone(),
            spent: kept.history.spent(),
            marks: kept.history.marks(),
            takes_speech: hub.central().talking.takes_speech(),
            takes_files: true,
        })
    })
}

pub(super) fn before(hub: &Hub, before: u64) -> Result<Entries, Refusal> {
    kept::with(hub, |kept| kept.history.before(before, PAGE))
}

pub(super) fn search(hub: &Hub, text: &str) -> Result<Entries, Refusal> {
    kept::with(hub, |kept| kept.history.search(text).map(|(found, _)| found))
}

/// Takes what the user says or, where it is `spoken`, their voice did, for `project` where they picked one, with
/// `files`.
pub(super) fn say(
    hub: &Arc<Hub>,
    once: &str,
    (text, spoken): (&str, bool),
    (project, files): (Option<&str>, Vec<SaidFile>),
) -> Result<Talk, Refusal> {
    super::takes(hub, spoken)?;
    turn::is_ready(hub)?;
    let text = text.trim();
    if (text.is_empty() && files.is_empty()) || text.chars().count() > SAID {
        let why = tf("Eine Nachricht hat 1 bis {} Zeichen.", &[&SAID.to_string()]);
        return Err(Refusal::coded(refusal::FAILED, why));
    }
    let files = attached::taken(files)?;
    let project = project.map(|project| work::visible_one(hub, project)).transpose()?;
    let said = Said::User {
        text: text.to_owned(),
        project,
        spoken,
        files: Vec::new(),
    };
    kept::with(hub, |kept| kept.history.say_with(once, said, files, now()))?;
    turn::rouse(hub);
    read(hub, None)
}

/// Ends an answer that was being written where it stands.
fn settle(kept: &mut Kept) -> std::io::Result<()> {
    let writes = |said: &Said| matches!(said, Said::Agent { writes: true, .. });
    let half: Vec<u64> = (kept.history.entries().iter())
        .filter(|entry| writes(&entry.said))
        .map(|entry| entry.id)
        .collect();
    for id in half {
        kept.history.change(id, |said| {
            if let Said::Agent { writes, .. } = said {
                *writes = false;
            }
        })?;
    }
    Ok(())
}

/// Ends the agent's work; what it gave others goes on.
pub(super) fn stop(hub: &Hub) -> Result<(), Refusal> {
    if !hub.central().talking.stop() {
        return Ok(());
    }
    kept::with(hub, |kept| {
        settle(kept)?;
        let text = t("Angehalten.").to_owned();
        kept.history.add(Said::Notice { text }, now()).map(drop)
    })
}

pub(super) fn clear(hub: &Hub) -> Result<(), Refusal> {
    hub.central().talking.stop();
    let cleared = kept::with(hub, |kept| {
        let cleared = kept.history.clear(now());
        cleared.and(attached::sweep(hub, kept))
    });
    hub.central().stir();
    cleared
}
