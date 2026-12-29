//! The rows of the Automation panel: the inbox above the project's automations, and below them the recurring orders of
//! its workflow file (E593, E598, E599).

use ide_automations::wire::{AutomationList, ProjectOrders};
use ide_automations::{Need, Run};
use splat_i18n::{t, tf};

use crate::model::{self, Words};

/// What a row stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Heading,
    /// The run of `automation` that began at `started` and wants something of the user.
    Need {
        automation: String,
        started: u64,
    },
    /// The automation with this id does nothing until the user agrees to it.
    Agree(String),
    /// The issue at this page, which waits for its release.
    Issue(String),
    /// The automation with this id.
    Automation(String),
    /// A recurring order, which only the workflow file changes.
    Recurring,
}

/// The kind of symbol a row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    None,
    Question,
    Acceptance,
    Finding,
    Failure,
    SignIn,
    Unclear,
    Waits,
    Issue,
    Running,
    On,
    Off,
    Recurring,
}

/// A row as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub subject: Subject,
    pub look: Look,
    pub title: String,
    pub detail: String,
    /// Where its switch stands; none where it has no switch.
    pub on: Option<bool>,
}

impl Line {
    fn heading(title: &str) -> Line {
        Line {
            subject: Subject::Heading,
            look: Look::None,
            title: title.to_owned(),
            detail: String::new(),
            on: None,
        }
    }

    pub fn is_heading(&self) -> bool {
        self.subject == Subject::Heading
    }

    /// Whether it waits for the user.
    pub fn is_open(&self) -> bool {
        matches!(
            self.subject,
            Subject::Need { .. } | Subject::Agree(_) | Subject::Issue(_)
        )
    }
}

/// The same item after a refresh, even if an inbox row appeared or went away.
pub(crate) fn position(rows: &[Line], subject: &Subject) -> Option<usize> {
    rows.iter().position(|row| row.subject == *subject)
}

fn look_of(run: &Run) -> Look {
    match run.need {
        Some(Need::Question) => Look::Question,
        Some(Need::Acceptance) => Look::Acceptance,
        Some(Need::Failure) => Look::Failure,
        Some(Need::SignIn) => Look::SignIn,
        Some(Need::Unclear) => Look::Unclear,
        Some(Need::Finding | Need::Unknown) | None => Look::Finding,
    }
}

/// The rows for `workspace` of what the server lists.
pub fn lines(listed: &AutomationList, project: &ProjectOrders, workspace: &str, words: &Words) -> Vec<Line> {
    let own = || (listed.automations.iter()).filter(|entry| entry.automation.workspace == workspace);
    let mut needs: Vec<(u64, Line)> = own()
        .flat_map(|entry| {
            entry.needs.iter().map(|run| {
                let line = Line {
                    subject: Subject::Need {
                        automation: entry.automation.id.clone(),
                        started: run.started,
                    },
                    look: look_of(run),
                    title: entry.automation.name.clone(),
                    detail: model::wants(run),
                    on: None,
                };
                (run.started, line)
            })
        })
        .collect();
    needs.sort_by_key(|(started, _)| std::cmp::Reverse(*started));
    let issues = project.issues.iter().map(|issue| Line {
        subject: Subject::Issue(issue.url.clone()),
        look: Look::Issue,
        title: format!("#{} {}", issue.number, issue.title),
        detail: (issue.why.clone()).unwrap_or_else(|| t("Wartet auf Freigabe durch einen Maintainer").to_owned()),
        on: None,
    });
    let waiting = own().filter(|entry| entry.waits).map(|entry| Line {
        subject: Subject::Agree(entry.automation.id.clone()),
        look: Look::Waits,
        title: entry.automation.name.clone(),
        detail: model::waits().to_owned(),
        on: None,
    });
    let needs = needs.into_iter().map(|(_, line)| line);
    let inbox: Vec<Line> = waiting.chain(needs).chain(issues).collect();
    let mut rows = Vec::new();
    if !inbox.is_empty() {
        rows.push(Line::heading(t("Wartet auf dich")));
        rows.extend(inbox);
    }
    let automations: Vec<Line> = own()
        .map(|entry| {
            let running = entry.last.as_ref().is_some_and(Run::is_running);
            Line {
                subject: Subject::Automation(entry.automation.id.clone()),
                look: match (running, entry.automation.on) {
                    (true, _) => Look::Running,
                    (false, true) if entry.waits => Look::Waits,
                    (false, true) => Look::On,
                    (false, false) => Look::Off,
                },
                title: entry.automation.name.clone(),
                detail: model::short(entry, listed.paused, words),
                on: Some(entry.automation.on),
            }
        })
        .collect();
    if !automations.is_empty() {
        if !rows.is_empty() || !project.recurring.is_empty() {
            rows.push(Line::heading(t("Automationen")));
        }
        rows.extend(automations);
    }
    if !project.recurring.is_empty() {
        rows.push(Line::heading(t("Aus der Workflow-Datei")));
        rows.extend(project.recurring.iter().map(|order| Line {
            subject: Subject::Recurring,
            look: Look::Recurring,
            title: order.title.clone(),
            detail: order.when.clone(),
            on: None,
        }));
    }
    rows
}

/// What the panel's symbol says of `rows` beside its name; none where nothing waits.
pub fn status(rows: &[Line]) -> Option<String> {
    match rows.iter().filter(|row| row.is_open()).count() {
        0 => None,
        count => Some(tf("{} warten auf dich", &[&count.to_string()])),
    }
}

#[cfg(test)]
mod tests {
    use ide_automations::wire::{ListedAutomation, Recurring, WaitingIssue};
    use ide_automations::{Automation, Outcome, Schedule, Work};

    use super::*;

    fn entry(id: &str, workspace: &str) -> ListedAutomation {
        ListedAutomation {
            automation: Automation {
                id: id.into(),
                name: format!("Name {id}"),
                workspace: workspace.into(),
                work: Work::Issues { most: 1 },
                schedule: Schedule::Minutes { count: 5 },
                on: true,
                most_minutes: None,
            },
            next: Some(9),
            last: None,
            gave_up: false,
            needs: Vec::new(),
            waits: false,
            mark: None,
        }
    }

    #[test]
    fn the_inbox_stands_above_the_projects_automations_and_the_workflow_file_below() {
        let words = Words {
            time: &|seconds| format!("t{seconds}"),
            days: &[],
        };
        let mut waits = entry("a", "w");
        for (started, need) in [(5, Need::Failure), (3, Need::Acceptance)] {
            waits.needs.push(Run {
                need: Some(need),
                ..Run::started(started).ended(started, Outcome::Done, "no disk".into())
            });
        }
        let mut listed = AutomationList {
            automations: vec![entry("b", "w"), entry("other", "elsewhere"), waits],
            ..AutomationList::default()
        };
        let mut project = ProjectOrders {
            recurring: vec![Recurring {
                title: "Update".into(),
                when: "Montags".into(),
            }],
            issues: vec![WaitingIssue {
                number: 7,
                title: "Crash".into(),
                url: "https://x/7".into(),
                author: None,
                body: String::new(),
                hash: String::new(),
                why: None,
            }],
            problem: None,
        };
        let rows = lines(&listed, &project, "w", &words);
        let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Wartet auf dich",
                "Name a",
                "Name a",
                "#7 Crash",
                "Automationen",
                "Name b",
                "Name a",
                "Aus der Workflow-Datei",
                "Update"
            ]
        );
        assert_eq!((rows[1].look, rows[2].look), (Look::Failure, Look::Acceptance));
        assert_eq!(rows[1].detail, "no disk");
        let look = |need| {
            look_of(&Run {
                need: Some(need),
                ..Run::started(1)
            })
        };
        assert_eq!((look(Need::SignIn), look(Need::Unclear)), (Look::SignIn, Look::Unclear));
        assert_eq!(status(&rows), Some("3 warten auf dich".into()));

        listed.automations[0].waits = true;
        let asked = lines(&listed, &project, "w", &words);
        assert_eq!(
            (&asked[1].subject, asked[1].look),
            (&Subject::Agree("b".into()), Look::Waits)
        );
        assert_eq!(status(&asked), Some("4 warten auf dich".into()));
        listed.automations[0].waits = false;

        let selected = rows[5].subject.clone();
        let cleared = rows[1].subject.clone();
        assert_eq!(position(&rows, &selected), Some(5));
        project = ProjectOrders::default();
        listed.automations.truncate(1);
        let rows = lines(&listed, &project, "w", &words);
        assert_eq!(position(&rows, &selected), Some(0));
        assert_eq!(position(&rows, &cleared), None);
        assert_eq!(rows.len(), 1, "one kind of rows needs no heading");
        assert_eq!((rows[0].on, rows[0].detail.as_str()), (Some(true), "t9"));
        assert_eq!(status(&rows), None);
    }
}
