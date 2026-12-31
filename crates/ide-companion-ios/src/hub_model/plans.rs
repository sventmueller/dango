//! The reminders, reports and automations of the central workspace as the iPhone lists them.

use ide_automations::wire::ListedAutomation;
use ide_automations::words::{Words, heading};
use ide_automations::{Automation, Run};
use ide_central::model::plans::{self, below, below_in_project, is_reminder, proposes, unseen};
use ide_central::wire::{AutomationPlace, EntryPlace, Plans, ProjectRef};
use splat_i18n::t;

/// Why the form of an automation is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    SetUp,
    Change,
    /// The user decides on a proposal of the agent.
    Agree,
}

impl Way {
    pub(crate) fn button(self) -> &'static str {
        match self {
            Way::SetUp => t("Einrichten"),
            Way::Change => t("Sichern"),
            Way::Agree => t("Bestätigen"),
        }
    }
}

/// An automation as a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    /// The name of an SF Symbol.
    pub(crate) symbol: &'static str,
    pub(crate) name: String,
    pub(crate) below: String,
    /// It wants something of the user.
    pub(crate) asks: bool,
}

/// `entry`, one of the central workspace's own.
pub(crate) fn own(entry: &ListedAutomation, words: &Words) -> Line {
    Line {
        symbol: if is_reminder(entry) { "bell" } else { "doc.text" },
        name: entry.automation.name.clone(),
        below: if entry.waits {
            proposes(&entry.automation, words)
        } else {
            below(entry, words)
        },
        asks: entry.waits || unseen(entry).is_some(),
    }
}

/// `entry` of a project whose schedules are `paused`.
pub(crate) fn of_project(entry: &ListedAutomation, paused: bool, words: &Words) -> Line {
    Line {
        symbol: "clock",
        name: entry.automation.name.clone(),
        below: below_in_project(entry, paused, words),
        asks: entry.waits || !entry.needs.is_empty(),
    }
}

/// Where `automation` of `project` opens.
pub(crate) fn place(project: &ProjectRef, automation: &Automation) -> EntryPlace {
    EntryPlace {
        workspace: project.workspace.clone(),
        project: project.name.clone(),
        automation: Some(AutomationPlace {
            automation: automation.id.clone(),
            name: automation.name.clone(),
            run: None,
        }),
        ..EntryPlace::default()
    }
}

/// The own automation `id` among `plans`.
pub(crate) fn find<'a>(plans: &'a Plans, id: &str) -> Option<&'a ListedAutomation> {
    plans.own.iter().find(|entry| entry.automation.id == id)
}

/// The runs of `entry` whose results the user can read, those they have not seen first.
pub(crate) fn results<'a>(entry: &'a ListedAutomation, words: &Words) -> Vec<(&'a Run, String, bool)> {
    if is_reminder(entry) {
        return Vec::new();
    }
    let seen = |run: &&Run| !run.is_running() && !entry.needs.iter().any(|new| new.started == run.started);
    let last = entry.last.as_ref().filter(seen);
    (entry.needs.iter().map(|run| (run, true)))
        .chain(last.map(|run| (run, false)))
        .map(|(run, new)| (run, heading(run, words), new))
        .collect()
}

/// What the user is asked before `automation` goes for good.
pub(crate) fn loss(entry: &ListedAutomation) -> &'static str {
    if is_reminder(entry) {
        t("Du wirst daran nicht mehr erinnert. Das lässt sich nicht widerrufen.")
    } else {
        t("Der Bericht läuft nicht mehr, und seine Ergebnisse werden gelöscht. Das lässt sich nicht widerrufen.")
    }
}

/// `automation` as its form changes it for `way` at `now`; none for one of a newer version.
pub(crate) fn draft(automation: &Automation, way: Way, now: u64) -> Option<plans::PlanDraft> {
    let mut draft = plans::PlanDraft::of(automation, now)?;
    draft.on |= way != Way::Change;
    Some(draft)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub_model::demo::pages::Sample;

    const NOW: u64 = 1_000_000;

    fn with_words<R>(read: impl FnOnce(&Words) -> R) -> R {
        let days = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"].map(str::to_owned);
        read(&Words {
            time: &|time| format!("t{time}"),
            days: &days,
        })
    }

    #[test]
    fn what_waits_for_the_user_asks_and_the_rest_does_not() {
        let plans = Sample::new(NOW).plans;
        let asks = |entry: &ListedAutomation| with_words(|words| own(entry, words)).asks;
        assert!(plans.own.iter().any(asks) && !plans.own.iter().all(asks));
        let proposed = plans.own.iter().find(|entry| entry.waits).expect("a proposal");
        assert!(
            with_words(|words| own(proposed, words)).below.contains('\n'),
            "what it reads"
        );
    }

    #[test]
    fn agreeing_switches_a_proposal_on_and_a_change_leaves_the_switch() {
        let plans = Sample::new(NOW).plans;
        let mut automation = plans.own[0].automation.clone();
        automation.on = false;
        let on = |way| draft(&automation, way, NOW).expect("a draft").on;
        assert!(on(Way::Agree) && on(Way::SetUp) && !on(Way::Change));
    }

    #[test]
    fn a_result_shows_once_and_a_reminder_has_none() {
        let plans = Sample::new(NOW).plans;
        let report = plans
            .own
            .iter()
            .find(|entry| unseen(entry).is_some() && !is_reminder(entry));
        let mut report = report.expect("a report with news").clone();
        report.last = report.needs.first().cloned();
        let read = |entry: &ListedAutomation| with_words(|words| results(entry, words).len());
        assert_eq!(read(&report), 1);
        let reminder = plans.own.iter().find(|entry| is_reminder(entry)).expect("a reminder");
        assert_eq!(read(reminder), 0);
        assert_ne!(loss(&report), loss(reminder));
    }

    #[test]
    fn an_automation_opens_in_its_project() {
        let plans = Sample::new(NOW).plans;
        let project = &plans.projects[0];
        let to = place(&project.project, &project.automations[0].automation);
        assert_eq!(to.workspace, project.project.workspace);
        assert!(find(&plans, &plans.own[0].automation.id).is_some() && find(&plans, "none").is_none());
    }
}
