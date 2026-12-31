//! What ran by itself, as the list of automations asks for it.

use ide_automations::{Ending, Outcome, Run};
use ide_central::wire::AutomationRuns;

use super::*;

#[test]
fn what_ran_shows_for_the_visible_projects_alone_and_with_its_log() {
    let served = Served::new("ctr-runs");
    served.set_automation(&served.project).expect("set");
    let now = now();
    let long = "line\n".repeat(400);
    let id = {
        let mut state = served.hub.automations().state();
        let id = state.book.listed(0).automations[0].automation.id.clone();
        for (at, ending) in [
            (now - 9000, Ending::failed("No access.")),
            (now - 60, Ending::done(long.clone())),
        ] {
            state.book.begin(&id, at).expect("it begins");
            state.book.end(&id, (at, at + 1), ending);
        }
        id
    };
    let runs = |since| -> AutomationRuns {
        let content = answer(&served.hub, Call::AutomationRuns { since }).expect("answered");
        content.read().expect("the runs")
    };
    let outcomes = |runs: &AutomationRuns| -> Vec<Outcome> {
        let all = runs.automations.iter().flat_map(|of| &of.runs);
        all.map(|run| run.outcome).collect()
    };
    let all = runs(None);
    assert_eq!(outcomes(&all), [Outcome::Done, Outcome::Failed], "the latest first");
    let project = all.automations[0]
        .project
        .as_ref()
        .map(|project| project.workspace.clone());
    assert_eq!(project.as_ref(), Some(&served.project));
    assert!(all.automations[0].runs[0].output.len() < long.len());
    assert_eq!(outcomes(&runs(Some(now - 3600))), [Outcome::Done]);

    let log = || {
        let call = Call::ReadRun {
            automation: id.clone(),
            started: now - 60,
        };
        answer(&served.hub, call).map(|content| content.read::<Run>().expect("a run").output)
    };
    assert_eq!(log().expect("its log").trim(), long.trim());
    let projects = VisibleProjects::Only { projects: Vec::new() };
    answer(&served.hub, Call::ChooseProjects { projects }).expect("chosen");
    assert!(runs(None).automations.is_empty(), "it sees the project no more");
    assert!(log().is_err(), "and reads no log of it");
}
