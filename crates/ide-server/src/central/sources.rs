//! What the central agent may read besides the projects, as the user chooses it (docs/phase-43.md, E625).

use std::path::PathBuf;

use ide_central::wire::{CentralSources, ConnectionChoice, FolderChoice, VisibleConnections};
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use super::kept;
use super::reading::refusal as unreadable;
use crate::hub::Hub;

/// How long the conversation may be kept, in days.
const DAYS: std::ops::RangeInclusive<u32> = 1..=3650;
/// How many folders it may read.
const FOLDERS: usize = 50;

pub(super) fn read(hub: &Hub) -> Result<CentralSources, Refusal> {
    let chosen = kept::with(hub, |kept| Ok(kept.sources.chosen().clone()))?;
    let listed = hub.connectors().desk().map(|desk| desk.list().connections);
    let choices = listed.unwrap_or_default().into_iter().map(|one| ConnectionChoice {
        visible: chosen.connections.holds(&one.id),
        connection: one.id,
        name: one.name,
    });
    let folders = chosen.folders.into_iter().map(|folder| FolderChoice {
        refused: unreadable(hub, &folder).map(str::to_owned),
        folder,
    });
    Ok(CentralSources {
        choices: choices.collect(),
        folders: folders.collect(),
        connections: chosen.connections,
        days: chosen.days,
    })
}

fn changed(hub: &Hub) -> Result<CentralSources, Refusal> {
    super::changed(hub);
    read(hub)
}

pub(super) fn choose_connections(hub: &Hub, connections: VisibleConnections) -> Result<CentralSources, Refusal> {
    kept::with(hub, |kept| {
        kept.sources.change(|chosen| chosen.connections = connections)
    })?;
    changed(hub)
}

pub(super) fn choose_folders(hub: &Hub, folders: Vec<PathBuf>) -> Result<CentralSources, Refusal> {
    let refused = |why: String| Refusal::coded(refusal::FAILED, why);
    if folders.len() > FOLDERS {
        return Err(refused(tf("Es gehen höchstens {} Ordner.", &[&FOLDERS.to_string()])));
    }
    let known = kept::with(hub, |kept| Ok(kept.sources.chosen().folders.clone()))?;
    let mut resolved: Vec<PathBuf> = Vec::new();
    for folder in folders {
        // One that was chosen before stays, also while it is not there, as on a disk that is not connected.
        if !known.contains(&folder) {
            let real = folder.canonicalize();
            let real = real.map_err(|_| refused(t("Diesen Ordner gibt es gerade nicht.").to_owned()))?;
            if let Some(why) = unreadable(hub, &real) {
                return Err(refused(format!("{}: {why}", folder.display())));
            }
            resolved.push(real);
        } else {
            resolved.push(folder);
        }
    }
    resolved.sort();
    resolved.dedup();
    kept::with(hub, |kept| kept.sources.change(|chosen| chosen.folders = resolved))?;
    changed(hub)
}

pub(super) fn keep_talk(hub: &Hub, days: u32) -> Result<CentralSources, Refusal> {
    if !DAYS.contains(&days) {
        let why = tf("Der Verlauf bleibt 1 bis {} Tage.", &[&DAYS.end().to_string()]);
        return Err(Refusal::coded(refusal::FAILED, why));
    }
    kept::with(hub, |kept| {
        kept.sources.change(|chosen| chosen.days = days)?;
        kept.history.prune(days, crate::automation_book::now())
    })?;
    changed(hub)
}
