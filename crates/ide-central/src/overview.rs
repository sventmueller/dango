//! The overview (E623): what waits for the user, runs and comes next, put together from what the iPhone's snapshot and
//! the list of the automations show, so there is no second truth beside them.

use std::collections::HashMap;

use ide_automations::wire::{AutomationList, ListedAutomation};
use ide_automations::{Need, Report, Run, Work, report};
use ide_companion::{Attention, Kind, Session, Source, Status, Workspace, attention, working};

use crate::wire::{
    AutomationPlace, CentralOverview, EntryPlace, NextEntry, RunningEntry, RunningKind, TaskLine, TaskState, Tasks,
    WaitingEntry, WaitsFor,
};

/// A visible project of the server.
pub struct Project {
    /// The id of the server's workspace.
    pub id: String,
    pub name: String,
    /// The same as the snapshot shows it, under the snapshot's own id.
    pub shown: Workspace,
    pub sessions: Vec<Session>,
}

/// What the snapshot leaves out of a thread or an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fact {
    /// What it waits for, where it does.
    pub why: WaitsFor,
    /// Since when it waits or runs, in seconds since 1970.
    pub since: Option<u64>,
}

/// The facts of the threads and orders the server runs.
#[derive(Default)]
pub struct Facts {
    /// By the id of the conversation.
    pub threads: HashMap<String, Fact>,
    /// By the ids of the workspace and the order.
    pub orders: HashMap<(String, String), Fact>,
}

struct Projects<'a>(&'a [Project]);

impl Source for Projects<'_> {
    fn workspaces(&self) -> Vec<Workspace> {
        self.0.iter().map(|project| project.shown.clone()).collect()
    }

    fn sessions(&self, workspace: &str) -> Vec<Session> {
        (self.0.iter())
            .filter(|project| project.shown.id == workspace)
            .flat_map(|project| project.sessions.clone())
            .collect()
    }
}

/// The groups of the overview; its id, its revision and whether it is on are the server's to say.
pub fn build(projects: &[Project], facts: &Facts, automations: &AutomationList) -> CentralOverview {
    let source = Projects(projects);
    let looking = Looking { projects, facts };
    let mut waiting: Vec<WaitingEntry> = (attention(&source).iter())
        .filter_map(|item| looking.waiting(item))
        .collect();
    let mut running: Vec<RunningEntry> = working(&source)
        .iter()
        .filter_map(|item| looking.running(item))
        .collect();
    let mut runs: Vec<(&Project, &ListedAutomation, &Run)> = Vec::new();
    for (project, entry) in looking.automations(automations) {
        if entry.waits {
            waiting.push(agreement(project, entry));
        }
        runs.extend(entry.needs.iter().map(|run| (project, entry, run)));
    }
    runs.sort_by_key(|(.., run)| std::cmp::Reverse(run.started));
    for (project, entry, run) in runs {
        need(&mut waiting, (project, entry), run);
    }
    // Stable, so within each half the order of the projects stays.
    waiting.sort_by_key(|entry| matches!(entry.why, WaitsFor::Finding | WaitsFor::Failure));
    for (project, entry) in looking.automations(automations) {
        if let Some(run) = entry.last.as_ref().filter(|run| run.is_running()) {
            at_work(&waiting, &mut running, (project, entry), run);
        }
    }
    let mut next: Vec<NextEntry> = (looking.automations(automations))
        .filter(|(_, entry)| entry.automation.on && !entry.gave_up && !entry.waits && !automations.paused)
        .filter_map(|(project, entry)| {
            Some(NextEntry {
                id: format!("next:{}", entry.automation.id),
                title: entry.automation.name.clone(),
                due: entry.next?,
                place: of_automation(project, entry, None),
            })
        })
        .collect();
    next.sort_by_key(|entry| entry.due);
    CentralOverview {
        projects: projects.len(),
        waiting,
        running,
        next,
        ..CentralOverview::default()
    }
}

/// The groups of what the central workspace `id`, called `name`, does by itself.
pub fn own(id: &str, name: &str, automations: &AutomationList) -> CentralOverview {
    let project = Project {
        id: id.to_owned(),
        name: name.to_owned(),
        shown: Workspace {
            id: id.to_owned(),
            name: name.to_owned(),
            path: String::new(),
            mac: String::new(),
            remote: None,
            agents: Vec::new(),
            trusted: true,
            runs_untrusted: false,
            orders: false,
            git: None,
            ci: None,
            served: None,
        },
        sessions: Vec::new(),
    };
    build(&[project], &Facts::default(), automations)
}

/// Adds the groups of `own` to those of the projects.
pub fn join(shown: &mut CentralOverview, own: CentralOverview) {
    shown.waiting.extend(own.waiting);
    shown.running.extend(own.running);
    shown.next.extend(own.next);
    shown.next.sort_by_key(|entry| entry.due);
}

/// The threads and orders of `projects`, those that wait first, then those that run; `is_given` says of a tab whether
/// the central agent started what runs in it.
pub fn tasks(projects: &[Project], facts: &Facts, is_given: &dyn Fn(&str) -> bool) -> Tasks {
    let looking = Looking { projects, facts };
    let of = |project: &Project, session: &Session| {
        let place = of_session(project, session);
        TaskLine {
            id: id_of(session, &place),
            what: match session.kind {
                Kind::Order => RunningKind::Order,
                Kind::Agent | Kind::Terminal => RunningKind::Thread,
            },
            title: session.title.clone(),
            line: session.detail.clone(),
            agent: session.agent.clone(),
            state: match session.status {
                Status::Waiting => TaskState::Waits,
                Status::Running => TaskState::Running,
                Status::Failed => TaskState::Failed,
                Status::Idle => TaskState::Done,
            },
            since: looking.fact(&place).and_then(|fact| fact.since),
            given: session.tab.as_deref().is_some_and(is_given),
            place,
        }
    };
    let sessions = projects
        .iter()
        .flat_map(|project| project.sessions.iter().map(move |session| (project, session)));
    let shown = sessions.filter(|(_, session)| session.kind != Kind::Terminal);
    let mut tasks: Vec<TaskLine> = shown.map(|(project, session)| of(project, session)).collect();
    tasks.sort_by_key(|task| match task.state {
        TaskState::Waits => 0,
        TaskState::Failed => 1,
        TaskState::Running => 2,
        _ => 3,
    });
    Tasks { tasks }
}

/// Takes over from `before` the times that differ by no more than two readings of the clock, so an overview in which
/// nothing happened stays the same.
pub fn steady(now: &mut CentralOverview, before: &CentralOverview) {
    let times = |entries: &[RunningEntry]| -> HashMap<String, Option<u64>> {
        entries.iter().map(|entry| (entry.id.clone(), entry.since)).collect()
    };
    let before = times(&before.running);
    for entry in &mut now.running {
        if let (Some(since), Some(Some(earlier))) = (entry.since, before.get(&entry.id))
            && since.abs_diff(*earlier) <= 2
        {
            entry.since = Some(*earlier);
        }
    }
}

struct Looking<'a> {
    projects: &'a [Project],
    facts: &'a Facts,
}

impl<'a> Looking<'a> {
    fn automations<'l>(
        &self,
        listed: &'l AutomationList,
    ) -> impl Iterator<Item = (&'a Project, &'l ListedAutomation)> + use<'a, 'l> {
        let projects = self.projects;
        (listed.automations.iter()).filter_map(move |entry| {
            let project = projects
                .iter()
                .find(|project| project.id == entry.automation.workspace)?;
            Some((project, entry))
        })
    }

    fn project(&self, item: &Attention) -> Option<&'a Project> {
        self.projects
            .iter()
            .find(|project| project.shown.id == item.workspace.id)
    }

    fn fact(&self, place: &EntryPlace) -> Option<Fact> {
        if let Some(order) = &place.order {
            return self
                .facts
                .orders
                .get(&(place.workspace.clone(), order.clone()))
                .copied();
        }
        self.facts.threads.get(place.thread.as_ref()?).copied()
    }

    fn waiting(&self, item: &Attention) -> Option<WaitingEntry> {
        let project = self.project(item)?;
        let Some(session) = &item.session else {
            return Some(WaitingEntry {
                id: format!("ci:{}", project.id),
                why: WaitsFor::Failure,
                title: project.name.clone(),
                detail: item.workspace.ci.as_ref().map(|ci| ci.text.clone()).unwrap_or_default(),
                agent: None,
                since: None,
                place: of_project(project),
            });
        };
        let place = of_session(project, session);
        let fact = self.fact(&place);
        let failed = session.status == Status::Failed;
        Some(WaitingEntry {
            id: id_of(session, &place),
            why: match fact {
                _ if failed => WaitsFor::Failure,
                Some(fact) => fact.why,
                None => WaitsFor::Question,
            },
            title: session.title.clone(),
            detail: session.detail.clone(),
            agent: session.agent.clone(),
            since: fact.and_then(|fact| fact.since),
            place,
        })
    }

    fn running(&self, item: &Attention) -> Option<RunningEntry> {
        let (project, session) = (self.project(item)?, item.session.as_ref()?);
        let place = of_session(project, session);
        Some(RunningEntry {
            id: id_of(session, &place),
            what: match session.kind {
                Kind::Order => RunningKind::Order,
                Kind::Agent | Kind::Terminal => RunningKind::Thread,
            },
            title: session.title.clone(),
            detail: session.detail.clone(),
            agent: session.agent.clone(),
            since: self.fact(&place).and_then(|fact| fact.since),
            place,
        })
    }
}

fn of_project(project: &Project) -> EntryPlace {
    EntryPlace {
        workspace: project.id.clone(),
        project: project.name.clone(),
        ..EntryPlace::default()
    }
}

fn of_session(project: &Project, session: &Session) -> EntryPlace {
    let order = (session.kind == Kind::Order)
        .then(|| session.id.strip_prefix(&format!("{}-order-", project.shown.id)))
        .flatten();
    EntryPlace {
        tab: session.tab.clone(),
        thread: session.thread.clone(),
        order: order.map(str::to_owned),
        ..of_project(project)
    }
}

fn of_automation(project: &Project, entry: &ListedAutomation, run: Option<&Run>) -> EntryPlace {
    let order = run.and_then(|run| run.orders.first());
    EntryPlace {
        tab: run.and_then(|run| run.tab.clone()),
        order: order.map(|order| order.id.clone()),
        automation: Some(AutomationPlace {
            automation: entry.automation.id.clone(),
            name: entry.automation.name.clone(),
            run: run.map(|run| run.started),
        }),
        reminder: matches!(entry.automation.work, Work::Reminder { .. }),
        ..of_project(project)
    }
}

/// The id of `session`'s entry, by what outlives a restart of the server where it has such an id.
fn id_of(session: &Session, place: &EntryPlace) -> String {
    match place {
        EntryPlace { order: Some(order), .. } => format!("order:{}:{order}", place.workspace),
        EntryPlace { tab: Some(tab), .. } => format!("tab:{tab}"),
        EntryPlace {
            thread: Some(thread), ..
        } => format!("thread:{thread}"),
        _ => format!("session:{}", session.id),
    }
}

fn agreement(project: &Project, entry: &ListedAutomation) -> WaitingEntry {
    WaitingEntry {
        id: format!("agree:{}", entry.automation.id),
        why: WaitsFor::Approval,
        title: entry.automation.name.clone(),
        detail: String::new(),
        agent: None,
        since: None,
        place: of_automation(project, entry, None),
    }
}

/// Whether an entry at `place` is about the tab or an order of `run`, one of the project `workspace`.
fn is_of(place: &EntryPlace, workspace: &str, run: &Run) -> bool {
    let is_tab = run.tab.is_some() && place.tab == run.tab;
    let is_order = |order: &String| run.orders.iter().any(|made| made.id == *order);
    place.workspace == workspace && (is_tab || place.order.as_ref().is_some_and(is_order))
}

/// Adds what `run` wants, unless its thread or one of its orders stands there for the same; that then names the run.
fn need(waiting: &mut Vec<WaitingEntry>, (project, entry): (&Project, &ListedAutomation), run: &Run) {
    let why = match run.need {
        Some(Need::Question) => WaitsFor::Question,
        Some(Need::Acceptance) => WaitsFor::Acceptance,
        Some(Need::Finding) => WaitsFor::Finding,
        Some(Need::Failure) => WaitsFor::Failure,
        Some(Need::SignIn) => WaitsFor::SignIn,
        Some(Need::Unclear) => WaitsFor::Unclear,
        Some(Need::Unknown) => WaitsFor::Unknown,
        None => return,
    };
    let place = of_automation(project, entry, Some(run));
    // These say more than that the thread or the order stands still.
    let is_own = matches!(why, WaitsFor::Finding | WaitsFor::SignIn | WaitsFor::Unclear);
    let mut told = false;
    for shown in waiting
        .iter_mut()
        .filter(|shown| !is_own && is_of(&shown.place, &project.id, run))
    {
        shown.place.automation.get_or_insert_with(|| AutomationPlace {
            automation: entry.automation.id.clone(),
            name: entry.automation.name.clone(),
            run: Some(run.started),
        });
        told = true;
    }
    if !told {
        waiting.push(WaitingEntry {
            id: format!("run:{}:{}", entry.automation.id, run.started),
            why,
            title: entry.automation.name.clone(),
            detail: said(run),
            agent: None,
            since: Some(run.ended.unwrap_or(run.started)),
            place,
        });
    }
}

/// What a finding or a failure says, in a line.
fn said(run: &Run) -> String {
    let last_line = || {
        run.output
            .lines()
            .rfind(|line| !line.trim().is_empty())
            .unwrap_or_default()
    };
    match (run.need, report(&run.output)) {
        (Some(Need::Finding), Report::Finding(what)) => what,
        (Some(Need::Failure | Need::SignIn | Need::Unclear), _) => last_line().trim().to_owned(),
        _ => String::new(),
    }
}

/// Adds `run`, which goes on, unless its thread or one of its orders already runs or waits.
fn at_work(
    waiting: &[WaitingEntry],
    running: &mut Vec<RunningEntry>,
    (project, entry): (&Project, &ListedAutomation),
    run: &Run,
) {
    let place = of_automation(project, entry, Some(run));
    let mut told = false;
    for shown in running.iter_mut().filter(|shown| is_of(&shown.place, &project.id, run)) {
        shown.place.automation.clone_from(&place.automation);
        told = true;
    }
    let waits = waiting.iter().any(|shown| {
        let is_same_run = shown.place.automation == place.automation;
        is_same_run || is_of(&shown.place, &project.id, run)
    });
    if !told && !waits {
        running.push(RunningEntry {
            id: format!("run:{}:{}", entry.automation.id, run.started),
            what: RunningKind::Automation,
            title: entry.automation.name.clone(),
            detail: String::new(),
            agent: None,
            since: Some(run.started),
            place,
        });
    }
}

#[cfg(test)]
mod tests;
