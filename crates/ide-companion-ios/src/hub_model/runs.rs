//! What an automation is set up to do and what it brought, as the iPhone shows it for one it cannot change itself.

use ide_automations::words::{Words, schedule};
use ide_automations::{Automation, Run, Work};
use ide_central::wire::{AutomationRuns, EntryPlace, RunsOf};
use splat_i18n::{t, tf};

/// The one with the id `id` among `runs`.
pub(crate) fn find<'a>(runs: &'a AutomationRuns, id: &str) -> Option<&'a RunsOf> {
    (runs.automations.iter()).find(|of| of.listed.automation.id == id)
}

/// Whether the run that began at `started` brought something the user has not seen. Only the central workspace's own can
/// be marked as seen from here.
pub(crate) fn is_new(of: &RunsOf, started: u64) -> bool {
    of.project.is_none() && of.listed.needs.iter().any(|run| run.started == started)
}

/// What `automation` does and when, each with its name; `named` names an agent by its id.
pub(crate) fn facts(
    automation: &Automation,
    words: &Words,
    named: impl Fn(&str) -> String,
) -> Vec<(&'static str, String)> {
    let (kind, agent, mode) = match &automation.work {
        Work::Script { .. } => (t("Skript"), None, None),
        Work::Prompt { agent, mode, .. } => (t("Prompt an einen Agenten"), Some(agent), mode.as_ref()),
        Work::Session(services) => (
            t("Prompt an einen Agenten"),
            services.agent.as_ref(),
            services.mode.as_ref(),
        ),
        Work::Connected(services) => (t("Prompt an ein Modell, das nur liest"), services.agent.as_ref(), None),
        Work::Order { .. } => (t("Auftrag der Software Factory"), None, None),
        Work::Issues { .. } => (t("Freigegebene Issues umsetzen"), None, None),
        Work::Distant(_) => (t("Auftrag auf einem anderen Server"), None, None),
        Work::Reminder { .. } => (t("Erinnerung"), None, None),
        Work::Brief(_) => (t("Bericht"), None, None),
        Work::Unknown => (t("Automation einer neueren Version"), None, None),
    };
    let mut facts = vec![
        (t("Art"), kind.to_owned()),
        (t("Zeitplan"), schedule(&automation.schedule, words)),
    ];
    facts.extend(agent.map(|agent| (t("Agent"), named(agent))));
    facts.extend(mode.map(|mode| (t("Modus"), mode.clone())));
    if let Work::Distant(distant) = &automation.work {
        facts.push((t("Server"), distant.server_name.clone()));
        facts.push((t("Projekt"), distant.project_name.clone()));
    }
    if let Some(minutes) = automation.most_minutes {
        facts.push((t("Längstens"), tf("{} min", &[&minutes.to_string()])));
    }
    facts
}

/// What `run` started in the project of `place` and the app can open: its thread and its orders, each by its name.
pub(crate) fn started(run: &Run, place: &EntryPlace) -> Vec<(String, EntryPlace)> {
    let of = || EntryPlace {
        workspace: place.workspace.clone(),
        project: place.project.clone(),
        ..EntryPlace::default()
    };
    let thread = run.tab.as_ref().map(|tab| EntryPlace {
        tab: Some(tab.clone()),
        ..of()
    });
    let mut started: Vec<_> = thread
        .map(|place| (t("Thread öffnen").to_owned(), place))
        .into_iter()
        .collect();
    // An order of another server is none of this one's.
    for order in run.orders.iter().filter(|order| order.server.is_none()) {
        let place = EntryPlace {
            order: Some(order.id.clone()),
            ..of()
        };
        started.push((order.title.clone(), place));
    }
    started
}

#[cfg(test)]
mod tests {
    use ide_automations::{Outcome, RunOrder, Schedule};
    use ide_central::wire::Call;

    use super::*;
    use crate::hub_model::demo::pages::Sample;

    fn sample() -> AutomationRuns {
        let mut sample = Sample::new(1_000_000);
        let answer = sample.answer(&Call::AutomationRuns { since: None }, &[]);
        serde_json::from_value(answer.expect("the sample has runs")).expect("they read back")
    }

    #[test]
    fn only_what_is_new_and_its_own_is_marked_as_seen() {
        let runs = sample();
        let own = find(&runs, "morning").expect("a report");
        assert!(is_new(own, own.runs[0].started));
        assert!(!is_new(own, own.runs[1].started));
        let tests = find(&runs, "tests").expect("a project's");
        assert!(tests.runs.iter().all(|run| !is_new(tests, run.started)));
    }

    #[test]
    fn a_prompt_says_who_works_and_what_on() {
        let automation = Automation {
            id: "a".into(),
            name: "A".into(),
            workspace: "w".into(),
            work: Work::Prompt {
                agent: "claude".into(),
                text: " Look for dead links. ".into(),
                mode: Some("plan".into()),
            },
            schedule: Schedule::Minutes { count: 30 },
            on: true,
            most_minutes: Some(20),
        };
        let words = Words {
            time: &|at| at.to_string(),
            days: &[],
        };
        let facts = facts(&automation, &words, str::to_uppercase);
        let named: Vec<&str> = facts.iter().map(|(name, _)| *name).collect();
        assert_eq!(named, [t("Art"), t("Zeitplan"), t("Agent"), t("Modus"), t("Längstens")]);
        assert_eq!(facts[2].1, "CLAUDE");
    }

    #[test]
    fn a_run_leads_to_what_it_started_here() {
        let order = |id: &str, server: Option<&str>| RunOrder {
            id: id.into(),
            title: id.to_uppercase(),
            server: server.map(str::to_owned),
        };
        let mut run = Run::started(1).ended(2, Outcome::Done, String::new());
        run.tab = Some("tab".into());
        run.orders = vec![order("a", None), order("b", Some("Studio"))];
        let place = EntryPlace {
            workspace: "w".into(),
            project: "App".into(),
            ..EntryPlace::default()
        };
        let started = started(&run, &place);
        assert_eq!(started.len(), 2);
        assert_eq!(started[0].1.tab.as_deref(), Some("tab"));
        assert_eq!((started[1].0.as_str(), started[1].1.order.as_deref()), ("A", Some("a")));
        assert_eq!(started[1].1.project, "App");
    }
}
