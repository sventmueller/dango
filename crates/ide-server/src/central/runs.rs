//! What ran by itself, its own and in the visible projects, for the list of automations.

use ide_automations::wire::ListedAutomation;
use ide_automations::{Book, Run};
use ide_central::wire::{AutomationRuns, ProjectRef, RunsOf};
use ide_wire::Refusal;

use super::kept;
use super::plans::{gone, offset, visible};
use crate::hub::Hub;

/// The automations of `book` with their runs that go on or ended after `since`.
fn of(book: &Book, since: Option<u64>) -> Vec<(ListedAutomation, Vec<Run>)> {
    let counts = |run: &Run| since.is_none_or(|since| run.ended.is_none_or(|ended| ended >= since));
    let listed = book.listed(0).automations.into_iter();
    listed
        .map(|listed| {
            let runs = book.runs(&listed.automation.id).unwrap_or_default().runs;
            (listed, runs.into_iter().filter(counts).collect())
        })
        .collect()
}

pub(super) fn read(hub: &Hub, since: Option<u64>) -> Result<AutomationRuns, Refusal> {
    let own = kept::where_any(hub, |kept| Ok(of(&kept.plans.book, since))).unwrap_or_default();
    let own = own.into_iter().map(|(listed, runs)| RunsOf {
        project: None,
        listed,
        runs,
    });
    let projects = visible(hub)?;
    let (theirs, paused) = {
        let state = hub.automations().state();
        (of(&state.book, since), state.book.listed(0).paused)
    };
    let theirs = theirs.into_iter().filter_map(|(listed, runs)| {
        let project = projects
            .iter()
            .find(|project| project.id == listed.automation.workspace)?;
        Some(RunsOf {
            project: Some(ProjectRef {
                workspace: project.id.clone(),
                name: project.name.clone(),
                path: project.path.clone(),
            }),
            listed,
            runs,
        })
    });
    Ok(AutomationRuns {
        offset: offset(),
        paused,
        automations: own.chain(theirs).collect(),
    })
}

/// The run of `automation` that began at `started`, whole.
pub(super) fn one(hub: &Hub, automation: &str, started: u64) -> Result<Run, Refusal> {
    let own = kept::where_any(hub, |kept| Ok(kept.plans.book.run(automation, started).cloned()));
    if let Some(run) = own.flatten() {
        return Ok(run);
    }
    let projects = visible(hub)?;
    let state = hub.automations().state();
    let kept = state
        .book
        .get(automation)
        .filter(|kept| projects.iter().any(|project| project.id == kept.workspace));
    let run = kept.and_then(|kept| state.book.run(&kept.id, started)).cloned();
    run.ok_or_else(gone)
}
