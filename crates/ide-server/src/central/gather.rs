//! What the overview is put together from: the iPhone's snapshot, the threads the server runs, the factory's panel and
//! the list of the automations.

use ide_central::overview::{Facts, Project, build, join, own};
use ide_central::wire::{Card, CardAsk, CentralOverview, EntryPlace, WaitingEntry, WaitsFor};
use ide_companion::{Kind, Status};
use ide_server_cloud::snapshot::snapshot;
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use crate::facts::{of_orders, of_thread};
use crate::hub::Hub;
use crate::sessions;

/// The most of a card's text that shows in a line, in characters.
const DETAIL: usize = 200;

/// The overview as the server stands now, without its revision.
pub(super) fn overview(hub: &Hub) -> Result<CentralOverview, Refusal> {
    let central = hub.central().book()?.central().to_owned();
    let on = hub.central().is_on();
    if !on {
        return Ok(CentralOverview {
            central,
            ..CentralOverview::default()
        });
    }
    let (projects, facts) = facts(hub)?;
    let automations = hub.automations().state().book.listed(0);
    let mut overview = build(&projects, &facts, &automations);
    // What it wants to do and does itself comes after what the projects wait for.
    let cards = super::cards::waiting(hub).into_iter();
    overview.waiting.extend(cards.map(|card| of_card(&central, card)));
    overview.waiting.extend(super::drafts::waiting(hub, &central));
    if let Some(plans) = super::plans::own(hub) {
        join(&mut overview, own(&central, t("Zentrale"), &plans));
    }
    Ok(CentralOverview {
        central,
        on,
        ..overview
    })
}

/// The visible projects, with what the server knows of their threads and orders beside the snapshot.
pub(super) fn facts(hub: &Hub) -> Result<(Vec<Project>, Facts), Refusal> {
    let agents = sessions::running(hub.agents())
        .ok_or_else(|| Refusal::coded(refusal::BUSY, "the agents did not answer in time"))?;
    let mut facts = Facts::default();
    for agent in &agents {
        facts
            .threads
            .insert(agent.thread.id().to_string(), of_thread(&agent.thread));
    }
    let projects = projects(hub, &agents)?;
    for (project, folder) in &projects {
        if project
            .sessions
            .iter()
            .any(|session| session.kind == Kind::Order && session.status != Status::Idle)
        {
            of_orders(hub, (&project.id, folder), &mut facts);
        }
    }
    Ok((projects.into_iter().map(|(project, _)| project).collect(), facts))
}

/// A card of the conversation, which opens there.
fn of_card(central: &str, (id, since, card): (u64, u64, Card)) -> WaitingEntry {
    let (why, title, detail) = match card.ask {
        CardAsk::Work {
            project: None, text, ..
        } => (WaitsFor::Question, t("Welches Projekt ist gemeint?").to_owned(), text),
        CardAsk::Work {
            project: Some(project),
            agent_name,
            text,
            ..
        } => (
            WaitsFor::Approval,
            tf("{} in {} beauftragen", &[&agent_name, &project.name]),
            text,
        ),
        CardAsk::Search { connection, target, .. } => (WaitsFor::Approval, tf("In {} suchen", &[&connection]), target),
        CardAsk::Calendar { question, text, .. } => (WaitsFor::Approval, question, text),
        CardAsk::Unknown => (WaitsFor::Approval, String::new(), String::new()),
    };
    let line = detail.lines().map(str::trim).find(|line| !line.is_empty());
    WaitingEntry {
        id: format!("card:{id}"),
        why,
        title,
        detail: line.unwrap_or_default().chars().take(DETAIL).collect(),
        agent: None,
        since: Some(since),
        place: EntryPlace {
            workspace: central.to_owned(),
            project: t("Zentrale").to_owned(),
            card: Some(id),
            ..EntryPlace::default()
        },
    }
}

/// The visible projects as the snapshot shows them, each with its folder.
pub(super) fn projects(hub: &Hub, agents: &[sessions::Agent]) -> Result<Vec<(Project, std::path::PathBuf)>, Refusal> {
    let identity = hub.companion().identity();
    let shown = snapshot(hub, agents, &identity);
    let ids = identity.ids();
    let listed = super::projects_of(hub);
    let book = hub.central().book()?;
    let visible = listed
        .into_iter()
        .filter(|project| book.sees(&project.id, &project.folder));
    let found = visible.filter_map(|project| {
        let id = ids.workspace(&project.folder);
        let workspace = shown.workspaces.iter().find(|workspace| workspace.id == id)?.clone();
        let sessions = shown.sessions.iter().filter(|session| session.workspace == id);
        let project_shown = Project {
            id: project.id,
            name: project.name,
            shown: workspace,
            sessions: sessions.cloned().collect(),
        };
        Some((project_shown, project.folder))
    });
    Ok(found.collect())
}
