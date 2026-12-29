//! What another server sees of this one: titles, conditions, counts and times of the projects it was given (E635).

use std::collections::BTreeMap;

use ide_central::overview::{Facts, Project, build};
use ide_central::wire::{CentralOverview, EntryPlace};
use ide_companion::{Kind, Status};
use ide_core::LockRepairing;
use ide_peering::wire::{Claim, Condition, ProjectState, Right, SharedEntry, SharedState};
use ide_server_cloud::snapshot::snapshot;
use ide_wire::{Refusal, refusal};

use super::talk::not_allowed;
use super::{granted, projects_of};
use crate::facts::{of_orders, of_thread};
use crate::hub::Hub;
use crate::linked_book::CentralSide;
use crate::net::devices;
use crate::sessions;

/// How many entries of a project are told; the counts hold all.
const MOST: usize = 100;
/// The longest title told.
const LONGEST: usize = 200;
/// What stands for the title of a thread that has something private in it, in every language.
const PRIVATE: &str = "Thread";

/// The projects `server` may see now.
fn allowed(hub: &Hub, server: &str, claim: Option<&Claim>) -> Result<Vec<String>, Refusal> {
    let projects = granted(hub, server, &Right::State, claim)?;
    if projects.is_empty() {
        return Err(not_allowed("the user does not let this server see how this one stands"));
    }
    Ok(projects)
}

pub(super) fn state(hub: &Hub, server: &str, claim: Option<&Claim>) -> Result<SharedState, Refusal> {
    let wanted = allowed(hub, server, claim)?;
    let states = {
        let _turn = (hub.links().gathering).lock_repairing("gathering what others see", |()| {});
        gathered(hub, &wanted)?
    };
    // The user may have taken some of it back while the agents answered.
    let still = allowed(hub, server, claim)?;
    Ok(SharedState {
        at: devices::now(),
        central: hub.links().central().and_then(CentralSide::mark),
        projects: (states.into_iter())
            .filter(|(id, _)| still.contains(id))
            .map(|(_, state)| state)
            .collect(),
    })
}

/// The projects `wanted` with how they stand, in the order of the server's list.
fn gathered(hub: &Hub, wanted: &[String]) -> Result<Vec<(String, ProjectState)>, Refusal> {
    let agents = sessions::running(hub.agents())
        .ok_or_else(|| Refusal::coded(refusal::BUSY, "the agents did not answer in time"))?;
    let mut facts = Facts::default();
    for agent in &agents {
        (facts.threads).insert(agent.thread.id().to_string(), of_thread(&agent.thread));
    }
    let identity = hub.companion().identity();
    let (shown, ids) = (snapshot(hub, &agents, &identity), identity.ids());
    let mut projects = Vec::new();
    for own in projects_of(hub).into_iter().filter(|own| wanted.contains(&own.id)) {
        let id = ids.workspace(&own.folder);
        let Some(workspace) = shown.workspaces.iter().find(|workspace| workspace.id == id) else {
            continue;
        };
        // Terminals are never shown, not even by the command they run.
        let sessions =
            (shown.sessions.iter()).filter(|session| session.workspace == id && session.kind != Kind::Terminal);
        let project = Project {
            id: own.id,
            name: own.name,
            shown: workspace.clone(),
            sessions: sessions.cloned().collect(),
        };
        if (project.sessions.iter()).any(|session| session.kind == Kind::Order && session.status != Status::Idle) {
            of_orders(hub, (&project.id, &own.folder), &mut facts);
        }
        projects.push(project);
    }
    let overview = build(&projects, &facts, &hub.automations().state().book.listed(0));
    let is_private = |thread: &str| (hub.connectors().desk()).is_some_and(|desk| desk.threads().of(thread).private);
    let mut states = told(&overview, &is_private);
    Ok((projects.into_iter())
        .map(|project| {
            let mut state = states.remove(&project.id).unwrap_or_default();
            state.title = shortened(&project.name);
            (project.id, state)
        })
        .collect())
}

fn shortened(title: &str) -> String {
    title.chars().take(LONGEST).collect()
}

/// What of `overview` is told, by the id of the project: the fields are picked one by one, so nothing new in the
/// overview gets out by itself.
fn told(overview: &CentralOverview, is_private: &dyn Fn(&str) -> bool) -> BTreeMap<String, ProjectState> {
    let title = |title: &str, place: &EntryPlace| match &place.thread {
        Some(thread) if is_private(thread) => PRIVATE.to_owned(),
        _ => shortened(title),
    };
    let waiting = (overview.waiting.iter()).map(|entry| (&entry.title, &entry.place, Condition::Waiting, entry.since));
    let running = (overview.running.iter()).map(|entry| (&entry.title, &entry.place, Condition::Running, entry.since));
    let next = (overview.next.iter()).map(|entry| (&entry.title, &entry.place, Condition::Planned, Some(entry.due)));
    let mut states: BTreeMap<String, ProjectState> = BTreeMap::new();
    for (name, place, condition, time) in waiting.chain(running).chain(next) {
        let state = states.entry(place.workspace.clone()).or_default();
        match condition {
            Condition::Waiting => state.waiting += 1,
            Condition::Running => state.running += 1,
            Condition::Planned | Condition::Unknown => {}
        }
        if state.entries.len() < MOST {
            state.entries.push(SharedEntry {
                title: title(name, place),
                condition,
                time,
            });
        }
    }
    states
}

#[cfg(test)]
mod tests;
