//! What stands in for the server in the `central` scenario where it has nothing without an agent that writes: a draft
//! and automations. It takes what the user does as the server would and keeps what was sent, which goes nowhere.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use ide_automations::wire::ListedAutomation;
use ide_automations::{Automation, Brief, Moment, Need, Outcome, Run, Schedule, Source, Weekday, Work};
use ide_central::wire::{
    AutomationRuns, Call, Draft, DraftAttachment, DraftDeed, DraftKind, DraftState, DraftText, Drafts, EntryPlace,
    Marks, PlanTemplate, Plans, ProjectPlans, ProjectRef, RunningKind, RunsOf, TaskLine, TaskState, Tasks,
};
use ide_wire::Content;

use crate::probe::StandIn;

pub(super) const DRAFT: &str = "d";
pub(super) const SUBJECT: &str = "Angebot Relaunch";
pub(super) const REFUSES: &str = "Der Mailserver lehnt die Adresse ab.";
pub(super) const PROPOSED: &str = "Wochenbericht";
pub(super) const REPORT: &str = "Morgenüberblick";
pub(super) const DUE: &str = "Steuerbescheid prüfen";
pub(super) const OF_PROJECT: &str = "Abhängigkeiten prüfen";
pub(super) const OUTPUT: &str = "Zwei Threads warten auf dich.";
pub(super) const TASK: &str = "Export als CSV";
pub(super) const REASON: &str = "Der Paketserver antwortet nicht.";
pub(super) const LOG: &str = "Prüfe 214 Abhängigkeiten";
const TEMPLATE: &str = "Tagesabschluss";

pub(super) struct Served {
    pub(super) draft: Option<Draft>,
    /// What was sent: the revision asked for, and the text it had.
    pub(super) sent: Vec<(u64, String)>,
    /// How often something was asked of the draft at a revision it no longer has.
    pub(super) stale: usize,
    pub(super) plans: Plans,
    /// The automations the user set.
    pub(super) set: Vec<Automation>,
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map(|since| since.as_secs()).unwrap_or_default()
}

fn draft() -> Draft {
    Draft {
        id: DRAFT.into(),
        revision: 1,
        kind: DraftKind::Mail,
        state: DraftState::Open,
        connection: "mail".into(),
        connection_name: "Büro".into(),
        action: "send".into(),
        action_title: "Mail senden".into(),
        target: "mail.example.org".into(),
        to: vec!["anna.beispiel@example.org".into(), "einkauf@example.org".into()],
        subject: Some(SUBJECT.into()),
        text: "Hallo Anna,\n\nanbei das Angebot für den Relaunch. Der Starttermin am 12. Januar passt uns gut.\n\nViele Grüße".into(),
        arguments: serde_json::Map::new(),
        takes_files: true,
        attachments: vec![DraftAttachment {
            id: "f".into(),
            name: "Angebot 2027-01.pdf".into(),
            size: 184_300,
        }],
        by_ai: true,
        marks: Marks::default(),
        note: String::new(),
        at: now(),
    }
}

fn brief(id: &str, name: &str) -> Automation {
    Automation {
        id: id.into(),
        name: name.into(),
        workspace: "stand-in".into(),
        work: Work::Brief(Brief {
            text: "Fasse zusammen, was in den Projekten auf mich wartet und was fertig wurde.".into(),
            projects: true,
            ..Brief::default()
        }),
        schedule: Schedule::Day {
            at: Moment::of(8, 0),
            days: Weekday::ALL.into_iter().take(5).collect(),
        },
        on: true,
        most_minutes: None,
    }
}

fn listed(automation: Automation) -> ListedAutomation {
    ListedAutomation {
        next: automation.on.then(|| now() + 7200),
        automation,
        last: None,
        gave_up: false,
        needs: Vec::new(),
        waits: false,
        mark: None,
    }
}

fn plans(project: &ProjectRef) -> Plans {
    let mut proposed = brief("week", PROPOSED);
    if let Work::Brief(brief) = &mut proposed.work {
        brief.calendar = true;
        brief.sources.push(Source {
            connection: "mail".into(),
            action: "list_messages".into(),
            arguments: serde_json::Map::from_iter([("folder".to_owned(), "INBOX".into())]),
            news: false,
        });
    }
    let run = Run {
        need: Some(Need::Finding),
        ..Run::started(now() - 3600).ended(now() - 3500, Outcome::Done, OUTPUT.into())
    };
    let reminder = Automation {
        work: Work::Reminder {
            text: DUE.into(),
            private: false,
        },
        schedule: Schedule::Once { time: now() - 600 },
        on: false,
        ..brief("tax", DUE)
    };
    let own = vec![
        ListedAutomation {
            waits: true,
            next: None,
            ..listed(proposed)
        },
        ListedAutomation {
            last: Some(run.clone()),
            needs: vec![run],
            ..listed(brief("morning", REPORT))
        },
        ListedAutomation {
            needs: vec![Run::started(now() - 600).ended(now() - 600, Outcome::Done, DUE.into())],
            ..listed(reminder)
        },
    ];
    let nightly = Automation {
        workspace: project.workspace.clone(),
        work: Work::Script {
            text: "true".into(),
            again_at_limit: false,
        },
        ..brief("deps", OF_PROJECT)
    };
    Plans {
        offset: 0,
        own,
        templates: vec![PlanTemplate {
            name: TEMPLATE.into(),
            about: "Was heute fertig wurde und was offen bleibt.".into(),
            automation: Automation {
                on: false,
                ..brief("evening", TEMPLATE)
            },
        }],
        projects: vec![ProjectPlans {
            project: project.clone(),
            automations: vec![listed(nightly)],
        }],
        paused: false,
    }
}

/// The automations of `plans` with a day of runs: those of the project failed, went well often and were stopped once.
fn runs(plans: &Plans) -> AutomationRuns {
    let run =
        |ago: u64, outcome, output: &str| Run::started(now() - ago).ended(now() - ago + 40, outcome, output.into());
    let of_project = || {
        let failed = run(9000, Outcome::Failed, &format!("{LOG}\n{REASON}"));
        let stopped = run(12_000, Outcome::Stopped, "");
        let good = (4..10).map(|hours| run(hours * 3600, Outcome::Done, "RESULT: nothing"));
        [failed, stopped].into_iter().chain(good).collect()
    };
    let own = plans.own.iter().map(|listed| RunsOf {
        project: None,
        listed: listed.clone(),
        runs: listed.last.iter().chain(&listed.needs).take(1).cloned().collect(),
    });
    let theirs = plans.projects.iter().flat_map(|project| {
        project.automations.iter().map(|listed| RunsOf {
            project: Some(project.project.clone()),
            listed: listed.clone(),
            runs: of_project(),
        })
    });
    AutomationRuns {
        offset: 0,
        paused: false,
        automations: own.chain(theirs).collect(),
    }
}

fn tasks(project: &ProjectRef) -> Tasks {
    let line = |id: &str, what, title: &str, state, line: &str| TaskLine {
        id: id.into(),
        what,
        title: title.into(),
        line: line.into(),
        agent: Some("claude".into()),
        state,
        since: Some(now() - 900),
        given: false,
        place: EntryPlace {
            workspace: project.workspace.clone(),
            project: project.name.clone(),
            ..EntryPlace::default()
        },
    };
    Tasks {
        tasks: vec![
            line(
                "1",
                RunningKind::Thread,
                "Login prüfen",
                TaskState::Waits,
                "Darf ich npm install ausführen?",
            ),
            line("2", RunningKind::Order, TASK, TaskState::Running, "Schreibt Tests"),
            line(
                "3",
                RunningKind::Thread,
                "Suche beschleunigen",
                TaskState::Done,
                "Der Index ist da.",
            ),
        ],
    }
}

impl Served {
    pub(super) fn new(project: &ProjectRef) -> Rc<RefCell<Served>> {
        Rc::new(RefCell::new(Served {
            draft: Some(draft()),
            sent: Vec::new(),
            stale: 0,
            plans: plans(project),
            set: Vec::new(),
        }))
    }

    /// What answers in the server's place out of `served`.
    pub(super) fn answers(served: &Rc<RefCell<Served>>, project: ProjectRef) -> StandIn {
        let served = Rc::clone(served);
        Rc::new(move |call| {
            let mut served = served.borrow_mut();
            let content = match call {
                Call::Drafts {} => served.drafts(),
                Call::UseDraft { revision, deed, .. } => {
                    served.does(*revision, deed);
                    served.drafts()
                }
                Call::Plans {} => Content::of(&served.plans),
                Call::Tasks {} => Content::of(&tasks(&project)),
                Call::AutomationRuns { .. } => Content::of(&runs(&served.plans)),
                Call::ReadRun { automation, started } => {
                    let runs = runs(&served.plans);
                    let mut runs = runs
                        .automations
                        .iter()
                        .filter(|of| of.listed.automation.id == *automation);
                    // The stand-in counts from the time it is asked, which may be a second later.
                    let is_it = |run: &&Run| run.started.abs_diff(*started) < 60;
                    Content::of(runs.next()?.runs.iter().find(is_it)?)
                }
                Call::SetPlan { automation } => {
                    served.set(automation);
                    Content::of(&served.plans)
                }
                Call::SeePlan { plan, .. } => {
                    served.sees(plan);
                    Content::of(&served.plans)
                }
                Call::ReadPlan { plan, .. } => {
                    let own = served.plans.own.iter().find(|entry| entry.automation.id == *plan);
                    Content::of(own.and_then(|entry| entry.last.as_ref())?)
                }
                _ => return None,
            };
            content.ok()
        })
    }

    fn drafts(&self) -> serde_json::Result<Content> {
        Content::of(&Drafts {
            drafts: self.draft.iter().cloned().collect(),
        })
    }

    /// The first time a draft is sent the service refuses it, after that nobody knows whether it arrived.
    fn does(&mut self, revision: u64, deed: &DraftDeed) {
        let Some(draft) = self.draft.as_mut() else { return };
        if draft.revision != revision {
            self.stale += 1;
            return;
        }
        match deed {
            DraftDeed::Change { content } => {
                let DraftText {
                    to,
                    subject,
                    text,
                    arguments,
                } = content.clone();
                (draft.to, draft.subject, draft.text, draft.arguments) = (to, subject, text, arguments);
                (draft.by_ai, draft.note) = (false, String::new());
                draft.revision += 1;
            }
            DraftDeed::Send {} => {
                draft.by_ai = false;
                if self.sent.is_empty() {
                    draft.note = REFUSES.into();
                } else {
                    (draft.state, draft.note) = (DraftState::Unclear, String::new());
                }
                self.sent.push((revision, draft.text.clone()));
            }
            DraftDeed::Discard {} => self.draft = None,
            _ => {}
        }
    }

    /// Changes the draft as another window would.
    pub(super) fn change_elsewhere(&mut self, text: &str) {
        if let Some(draft) = self.draft.as_mut() {
            draft.text = text.into();
            draft.revision += 1;
        }
    }

    fn set(&mut self, automation: &Automation) {
        self.set.push(automation.clone());
        self.plans.own.retain(|entry| entry.automation.id != automation.id);
        self.plans.own.push(listed(automation.clone()));
    }

    fn sees(&mut self, plan: &str) {
        let is_done = |entry: &ListedAutomation| matches!(entry.automation.schedule, Schedule::Once { .. });
        self.plans
            .own
            .retain(|entry| entry.automation.id != plan || !is_done(entry));
        for entry in &mut self.plans.own {
            if entry.automation.id == plan {
                entry.needs.clear();
            }
        }
    }
}
