//! What the sample central workspace holds beside its conversation, and how it answers the calls about that.

use ide_automations::wire::ListedAutomation;
use ide_automations::{Automation, Brief, Moment, Need, Outcome, Run, Schedule, Weekday, Work};
use ide_central::wire::{
    AttachedFile, AutomationRuns, Call, CentralSettings, CentralSources, ConnectionChoice, Draft, DraftAttachment,
    DraftDeed, DraftKind, DraftState, Drafts, Entries, EntryPlace, FolderChoice, Marks, Memory, Note, OfferedModel,
    Operator, OperatorChoice, Operators, PlanTemplate, Plans, ProjectChoice, ProjectPlans, ProjectRef, QuietHours,
    RunningKind, RunsOf, TalkEntry, TaskLine, TaskState, Tasks, Version, Versions, VisibleConnections, VisibleProjects,
};
use serde_json::{Map, Value, json};

#[cfg(test)]
use crate::hub_model::settings::Settings;

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

/// A page of text, as the sample's only file.
const FILE: &str = "UmVsZWFzZSAyLjQKCi0gU2lnbmluZyBpbiB3b3JrcyBhZ2FpbiBhZnRlciBhbiB1cGRhdGUuCg==";

pub(crate) struct Sample {
    now: u64,
    pub(crate) drafts: Drafts,
    pub(crate) plans: Plans,
    pub(crate) memory: Memory,
    pub(crate) operators: Operators,
    tasks: Tasks,
    settings: CentralSettings,
    sources: CentralSources,
}

fn project(id: &str, name: &str, path: &str) -> ProjectRef {
    ProjectRef {
        workspace: id.into(),
        name: name.into(),
        path: path.into(),
    }
}

impl Sample {
    /// The sample at `now`, in seconds since 1970.
    pub(crate) fn new(now: u64) -> Sample {
        Sample {
            now,
            drafts: drafts(now),
            plans: plans(now),
            memory: memory(now),
            operators: operators(),
            tasks: tasks(now),
            settings: settings(),
            sources: sources(),
        }
    }

    #[cfg(test)]
    pub(crate) fn settings(&self) -> Settings {
        Settings {
            central: self.settings.clone(),
            sources: self.sources.clone(),
            operators: self.operators.clone(),
        }
    }

    /// What a server would answer to `call`, with `entries` as its conversation; none for a call it has no sample of.
    pub(crate) fn answer(&mut self, call: &Call, entries: &[TalkEntry]) -> Option<Value> {
        let answered = match call {
            Call::Drafts {} => serde_json::to_value(&self.drafts),
            Call::UseDraft { draft, deed, .. } => {
                self.use_draft(draft, deed);
                serde_json::to_value(&self.drafts)
            }
            Call::ReadAttachment { .. } | Call::ReadSaidFile { .. } => serde_json::to_value(AttachedFile {
                name: "Release 2.4.txt".into(),
                content: FILE.into(),
            }),
            Call::Tasks {} => serde_json::to_value(&self.tasks),
            Call::Memory { search } => serde_json::to_value(self.found(search)),
            Call::SetInstructions { .. }
            | Call::SaveNote { .. }
            | Call::AcceptNote { .. }
            | Call::DeleteNote { .. } => {
                self.remember(call);
                serde_json::to_value(&self.memory)
            }
            Call::EarlierVersions { .. } => serde_json::to_value(self.versions()),
            Call::SearchTalk { text } => serde_json::to_value(sought(entries, text)),
            Call::Operators {} => serde_json::to_value(&self.operators),
            Call::ChooseOperator { operator } => {
                self.operators.chosen = Some(operator.clone());
                serde_json::to_value(&self.operators)
            }
            Call::CentralSources {} => serde_json::to_value(&self.sources),
            Call::ChooseConnections { .. } | Call::KeepTalk { .. } => {
                self.choose(call);
                serde_json::to_value(&self.sources)
            }
            Call::CentralSettings {} => serde_json::to_value(&self.settings),
            Call::ChooseProjects { .. } | Call::KeepQuiet { .. } => {
                self.choose(call);
                serde_json::to_value(&self.settings)
            }
            Call::ReadPlan { plan, .. } => serde_json::to_value(self.run_of(plan)?),
            Call::AutomationRuns { .. } => serde_json::to_value(self.runs()),
            Call::ReadRun { automation, started } => serde_json::to_value(self.run(automation, *started)?),
            Call::Plans {} => serde_json::to_value(&self.plans),
            Call::SetPlan { .. }
            | Call::SwitchPlan { .. }
            | Call::RemovePlan { .. }
            | Call::RunPlan { .. }
            | Call::SeePlan { .. } => {
                self.plan(call);
                serde_json::to_value(&self.plans)
            }
            _ => return None,
        };
        answered.ok()
    }

    fn use_draft(&mut self, id: &str, deed: &DraftDeed) {
        if let DraftDeed::Discard {} = deed {
            return self.drafts.drafts.retain(|draft| draft.id != id);
        }
        let Some(draft) = self.drafts.drafts.iter_mut().find(|draft| draft.id == id) else {
            return;
        };
        draft.revision += 1;
        draft.at = self.now;
        draft.by_ai = false;
        match deed {
            DraftDeed::Change { content } => {
                draft.to.clone_from(&content.to);
                draft.subject.clone_from(&content.subject);
                draft.text.clone_from(&content.text);
                draft.arguments.clone_from(&content.arguments);
            }
            DraftDeed::Attach { name, content } => draft.attachments.push(DraftAttachment {
                id: format!("{}-{name}", draft.revision),
                name: name.clone(),
                size: content.len() as u64 / 4 * 3,
            }),
            DraftDeed::Detach { attachment } => draft.attachments.retain(|file| file.id != *attachment),
            DraftDeed::Send {} => {
                draft.state = DraftState::Sent;
                draft.note.clear();
            }
            DraftDeed::Discard {} | DraftDeed::Unknown => {}
        }
    }

    fn found(&self, search: &str) -> Memory {
        let search = search.trim().to_lowercase();
        let holds = |note: &&Note| note.text.to_lowercase().contains(&search);
        Memory {
            instructions: self.memory.instructions.clone(),
            notes: self.memory.notes.iter().filter(holds).cloned().collect(),
        }
    }

    fn remember(&mut self, call: &Call) {
        let at = self.now;
        let notes = &mut self.memory.notes;
        match call {
            Call::SetInstructions { text } => self.memory.instructions.clone_from(text),
            Call::SaveNote { note: Some(id), text } => {
                for note in notes.iter_mut().filter(|note| note.id == *id) {
                    note.text.clone_from(text);
                    (note.proposed, note.at) = (false, at);
                }
            }
            Call::SaveNote { note: None, text } => {
                let id = format!("note-{}", notes.len() + 1);
                notes.push(note(&id, text, at));
            }
            Call::AcceptNote { note } => {
                for one in notes.iter_mut().filter(|one| one.id == *note) {
                    one.proposed = false;
                    one.marks.foreign = false;
                }
            }
            Call::DeleteNote { note } => notes.retain(|one| one.id != *note),
            _ => {}
        }
    }

    fn versions(&self) -> Versions {
        Versions {
            versions: vec![Version {
                text: "Answer briefly.".into(),
                until: self.now - 3 * DAY,
            }],
        }
    }

    fn choose(&mut self, call: &Call) {
        match call {
            Call::ChooseConnections { connections } => {
                for choice in &mut self.sources.choices {
                    choice.visible = connections.holds(&choice.connection);
                }
                self.sources.connections = connections.clone();
            }
            Call::KeepTalk { days } => self.sources.days = *days,
            Call::ChooseProjects { projects } => {
                for choice in &mut self.settings.choices {
                    let listed = |ids: &[String]| ids.contains(&choice.workspace);
                    choice.visible = !choice.barred
                        && match projects {
                            VisibleProjects::All { except } => !listed(except),
                            VisibleProjects::Only { projects } => listed(projects),
                        };
                }
                self.settings.visible = projects.clone();
            }
            Call::KeepQuiet { hours } => self.settings.quiet = *hours,
            _ => {}
        }
    }

    /// All that ran by itself, the project's with the runs of some nights.
    fn runs(&self) -> AutomationRuns {
        let own = self.plans.own.iter().map(|listed| {
            let mut runs: Vec<Run> = listed.last.iter().cloned().collect();
            if listed.automation.id == "morning" {
                let before = self.now - DAY;
                let output = "Nothing waits for you.\n\nREPORT: nothing";
                runs.push(Run::started(before).ended(before + 32, Outcome::Done, output.into()));
            }
            RunsOf {
                project: None,
                listed: listed.clone(),
                runs,
            }
        });
        let of_projects = self.plans.projects.iter().flat_map(|of| {
            of.automations.iter().map(|listed| RunsOf {
                project: Some(of.project.clone()),
                listed: listed.clone(),
                runs: nights(self.now),
            })
        });
        AutomationRuns {
            offset: self.plans.offset,
            paused: self.plans.paused,
            automations: own.chain(of_projects).collect(),
        }
    }

    /// The run that began at `started`, or the first that failed for one it has not.
    fn run(&self, automation: &str, started: u64) -> Option<Run> {
        let runs = self.runs();
        let of = (runs.automations.iter()).find(|of| of.listed.automation.id == automation)?;
        let known = of.runs.iter().find(|run| run.started == started);
        let known = known.or_else(|| of.runs.iter().find(|run| run.fails()));
        known.or(of.runs.first()).cloned()
    }

    fn run_of(&self, plan: &str) -> Option<Run> {
        let entry = self.plans.own.iter().find(|entry| entry.automation.id == plan)?;
        entry.needs.first().or(entry.last.as_ref()).cloned()
    }

    fn plan(&mut self, call: &Call) {
        let now = self.now;
        let own = &mut self.plans.own;
        match call {
            Call::SetPlan { automation } => {
                let made = ListedAutomation {
                    next: automation.on.then_some(now + DAY),
                    ..listed(automation.clone())
                };
                match own.iter_mut().find(|entry| entry.automation.id == automation.id) {
                    Some(entry) => *entry = made,
                    None => own.push(made),
                }
            }
            Call::RemovePlan { plan } => own.retain(|entry| entry.automation.id != *plan),
            Call::SwitchPlan { plan, on } => {
                for entry in own.iter_mut().filter(|entry| entry.automation.id == *plan) {
                    entry.automation.on = *on;
                    entry.next = on.then_some(now + DAY);
                }
            }
            Call::RunPlan { plan } => {
                for entry in own.iter_mut().filter(|entry| entry.automation.id == *plan) {
                    entry.last = Some(Run::started(now));
                }
            }
            Call::SeePlan { plan, started } => {
                for entry in own.iter_mut().filter(|entry| entry.automation.id == *plan) {
                    entry.needs.retain(|run| run.started != *started);
                }
            }
            _ => {}
        }
    }
}

fn sought(entries: &[TalkEntry], text: &str) -> Entries {
    let text = text.trim().to_lowercase();
    let holds = |entry: &&TalkEntry| {
        let said = serde_json::to_string(&entry.said).unwrap_or_default();
        said.to_lowercase().contains(&text)
    };
    Entries {
        entries: entries.iter().rev().filter(holds).cloned().collect(),
        earlier: false,
    }
}

fn drafts(now: u64) -> Drafts {
    let mail = Draft {
        id: "mail".into(),
        revision: 3,
        kind: DraftKind::Mail,
        state: DraftState::Open,
        connection: "gmail".into(),
        connection_name: "Gmail".into(),
        action: "send_message".into(),
        action_title: "Send mail".into(),
        target: "Gmail".into(),
        to: vec!["kim@example.com".into(), "lee@example.com".into()],
        subject: Some("Release 2.4 on Friday".into()),
        text:
            "Hello Kim, hello Lee,\n\nrelease 2.4 is ready and goes out on Friday at ten. The notes are attached.\n\n\
               Please tell me by Thursday if anything is missing.\n\nBest wishes"
                .into(),
        arguments: Map::new(),
        takes_files: true,
        attachments: vec![DraftAttachment {
            id: "notes".into(),
            name: "Release 2.4.txt".into(),
            size: 2_400,
        }],
        by_ai: true,
        marks: Marks {
            private: true,
            foreign: false,
        },
        note: String::new(),
        at: now - 900,
    };
    let comment = Draft {
        id: "comment".into(),
        revision: 1,
        kind: DraftKind::Message,
        connection: "linear".into(),
        connection_name: "Linear".into(),
        action: "create_comment".into(),
        action_title: "Comment on an issue".into(),
        target: "Linear".into(),
        to: Vec::new(),
        subject: None,
        text: "The login form loses the session because the cookie expires too early. A fix is in review.".into(),
        arguments: Map::from_iter([("issue".to_owned(), json!("APP-214"))]),
        takes_files: false,
        attachments: Vec::new(),
        marks: Marks {
            private: true,
            foreign: true,
        },
        at: now - 2 * HOUR,
        ..mail.clone()
    };
    let unclear = Draft {
        id: "unclear".into(),
        state: DraftState::Unclear,
        text: "Prices on the start page are out of date.".into(),
        by_ai: false,
        arguments: Map::from_iter([("issue".to_owned(), json!("SITE-31"))]),
        at: now - 5 * HOUR,
        ..comment.clone()
    };
    let sent = Draft {
        id: "sent".into(),
        state: DraftState::Sent,
        subject: Some("Notes of the planning".into()),
        by_ai: false,
        at: now - DAY,
        ..mail.clone()
    };
    Drafts {
        drafts: vec![mail, comment, unclear, sent],
    }
}

fn listed(automation: Automation) -> ListedAutomation {
    ListedAutomation {
        automation,
        next: None,
        last: None,
        gave_up: false,
        needs: Vec::new(),
        waits: false,
        mark: None,
    }
}

fn automation(id: &str, name: &str, work: Work, schedule: Schedule) -> Automation {
    Automation {
        id: id.into(),
        name: name.into(),
        workspace: "hub".into(),
        work,
        schedule,
        on: true,
        most_minutes: None,
    }
}

fn brief(text: &str, calendar: bool) -> Work {
    Work::Brief(Brief {
        text: text.into(),
        projects: true,
        calendar,
        ..Brief::default()
    })
}

fn morning(id: &str) -> Automation {
    let schedule = Schedule::Day {
        at: Moment::of(8, 0),
        days: (1..=5).map(Weekday).collect(),
    };
    let work = brief("What waits for me today, and what ran overnight?", true);
    automation(id, "Morning overview", work, schedule)
}

fn plans(now: u64) -> Plans {
    let output = "Two things wait for you:\n\n- **App**: Claude asks about the login form.\n- **Website**: the release \
                  notes need a yes.\n\nThe nightly tests passed in all three projects.";
    let run = Run {
        need: Some(Need::Finding),
        ..Run::started(now - 4 * HOUR).ended(now - 4 * HOUR + 40, Outcome::Done, output.into())
    };
    let report = ListedAutomation {
        next: Some(now + 20 * HOUR),
        last: Some(run.clone()),
        needs: vec![run],
        ..listed(morning("morning"))
    };
    let call = Work::Reminder {
        text: "Call the tax office back".into(),
        private: false,
    };
    let time = (now / HOUR + 3) * HOUR;
    let reminder = ListedAutomation {
        next: Some(time),
        ..listed(automation(
            "call",
            "Call the tax office back",
            call,
            Schedule::Once { time },
        ))
    };
    let friday = Schedule::Day {
        at: Moment::of(16, 0),
        days: vec![Weekday(5)],
    };
    let work = brief("What did the projects finish this week?", false);
    let proposal = ListedAutomation {
        waits: true,
        ..listed(automation("week", "Review of the week", work, friday.clone()))
    };
    let nightly = Work::Script {
        text: "make test".into(),
        again_at_limit: false,
    };
    let every_night = Schedule::Day {
        at: Moment::of(2, 0),
        days: Vec::new(),
    };
    let tests = ListedAutomation {
        next: Some(now + 14 * HOUR),
        last: nights(now).into_iter().next(),
        ..listed(automation("tests", "Nightly tests", nightly, every_night))
    };
    let mut offered = automation("news", "News from the projects", brief("What is new?", false), friday);
    offered.on = false;
    Plans {
        offset: 60,
        own: vec![proposal, report, reminder],
        templates: vec![PlanTemplate {
            name: "News from the projects".into(),
            about: "Sums up on Friday what the projects finished and what is stuck.".into(),
            automation: offered,
        }],
        projects: vec![ProjectPlans {
            project: project("app", "App", "~/Repos/app"),
            automations: vec![tests],
        }],
        paused: false,
    }
}

fn nights(now: u64) -> Vec<Run> {
    let night = |days: u64, outcome, output: &str| {
        let at = now - 10 * HOUR - days * DAY;
        Run::started(at).ended(at + 300, outcome, output.into())
    };
    let failed = "Running 214 tests\n\n    cargo test -p shop\n\n213 passed, 1 failed\ncart::adds_taxes: expected 119, got \
                  100";
    vec![
        night(0, Outcome::Failed, failed),
        night(1, Outcome::Done, "214 passed"),
        night(2, Outcome::Done, "214 passed"),
        night(9, Outcome::Stopped, "Stopped."),
    ]
}

fn note(id: &str, text: &str, at: u64) -> Note {
    Note {
        id: id.into(),
        text: text.into(),
        proposed: false,
        marks: Marks::default(),
        at,
    }
}

fn memory(now: u64) -> Memory {
    let proposed = Note {
        proposed: true,
        marks: Marks {
            private: false,
            foreign: true,
        },
        ..note("n1", "The supplier delivers on Tuesdays only.", now - HOUR)
    };
    Memory {
        instructions: "Answer briefly and in German. Name the project first, then what is open.".into(),
        notes: vec![
            proposed,
            note(
                "n2",
                "Releases go out on Fridays, never before a holiday.",
                now - 2 * DAY,
            ),
            note("n3", "Kim decides on prices, Lee on the design.", now - 9 * DAY),
        ],
    }
}

fn operators() -> Operators {
    let model = |id: &str, name: &str| OfferedModel {
        id: id.into(),
        name: name.into(),
        model: name.into(),
    };
    let agent = |id: &str, name: &str, models: &[&str]| OperatorChoice {
        id: id.into(),
        name: name.into(),
        refused: None,
        models: models.iter().map(|id| (*id).to_owned()).collect(),
        subscription: Some(!models.is_empty()),
        hint: None,
    };
    let codex = OperatorChoice {
        hint: Some("Sign in to Codex in a terminal of this server first.".into()),
        ..agent("codex", "Codex", &[])
    };
    Operators {
        chosen: Some(Operator {
            agent: "claude".into(),
            model: "opus".into(),
        }),
        suggested: None,
        agents: vec![
            agent("claude", "Claude", &["opus", "sonnet"]),
            agent("opencode", "OpenCode", &["gpt"]),
            codex,
        ],
        models: vec![model("opus", "Opus"), model("sonnet", "Sonnet"), model("gpt", "GPT")],
    }
}

fn settings() -> CentralSettings {
    let choice = |id: &str, name: &str, visible, barred| ProjectChoice {
        workspace: id.into(),
        name: name.into(),
        path: format!("~/Repos/{id}"),
        visible,
        barred,
    };
    CentralSettings {
        central: "hub".into(),
        on: true,
        visible: VisibleProjects::All {
            except: vec!["archive".into()],
        },
        choices: vec![
            choice("app", "App", true, false),
            choice("site", "Website", true, false),
            choice("archive", "Archive", false, false),
            choice("secrets", "Secrets", false, true),
        ],
        quiet: Some(QuietHours {
            from: Moment::of(22, 0),
            to: Moment::of(7, 0),
        }),
    }
}

fn sources() -> CentralSources {
    let choice = |id: &str, name: &str, visible| ConnectionChoice {
        connection: id.into(),
        name: name.into(),
        visible,
    };
    CentralSources {
        connections: VisibleConnections::Only {
            connections: vec!["gmail".into(), "linear".into()],
        },
        choices: vec![
            choice("gmail", "Gmail", true),
            choice("linear", "Linear", true),
            choice("slack", "Slack", false),
        ],
        folders: vec![FolderChoice {
            folder: "/Users/kim/Documents/Contracts".into(),
            refused: None,
        }],
        days: 365,
    }
}

fn tasks(now: u64) -> Tasks {
    let task = |id: &str, title: &str, state, line: &str, place: EntryPlace| TaskLine {
        id: id.into(),
        what: RunningKind::Thread,
        title: title.into(),
        line: line.into(),
        agent: Some("claude".into()),
        state,
        since: Some(now - 1200),
        given: false,
        place,
    };
    let at = |id: &str, name: &str, thread: &str| EntryPlace {
        workspace: id.into(),
        project: name.into(),
        thread: Some(thread.into()),
        ..EntryPlace::default()
    };
    let asked = at("app", "App", "thread-app-3");
    let priced = at("site", "Website", "thread-site-1");
    Tasks {
        tasks: vec![
            task(
                "t1",
                "Fix the login form",
                TaskState::Waits,
                "Which cookie should stay?",
                asked,
            ),
            task(
                "t2",
                "Update the start page",
                TaskState::Failed,
                "The build ended with an error",
                at("site", "Website", "thread-site-2"),
            ),
            TaskLine {
                given: true,
                ..task(
                    "t3",
                    "New pricing page",
                    TaskState::Running,
                    "Writing pricing.html",
                    priced,
                )
            },
            task(
                "t4",
                "Tidy the settings",
                TaskState::Done,
                "",
                at("app", "App", "thread-app-1"),
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask<T: serde::de::DeserializeOwned>(sample: &mut Sample, call: &Call) -> T {
        let answer = sample.answer(call, &[]).expect("an answer");
        serde_json::from_value(answer).expect("of the kind asked for")
    }

    #[test]
    fn the_sample_answers_as_a_server_does() {
        let mut sample = Sample::new(1_000_000);
        let plans: Plans = ask(&mut sample, &Call::RemovePlan { plan: "call".into() });
        assert_eq!(plans.own.len(), 2);
        let memory: Memory = ask(&mut sample, &Call::AcceptNote { note: "n1".into() });
        assert!(memory.notes.iter().all(|note| !note.proposed));
        let found: Memory = ask(
            &mut sample,
            &Call::Memory {
                search: "PRICES".into(),
            },
        );
        assert_eq!(found.notes.len(), 1);
        let projects = VisibleProjects::All { except: Vec::new() };
        let settings: CentralSettings = ask(&mut sample, &Call::ChooseProjects { projects });
        assert_eq!(
            settings.choices.iter().filter(|choice| !choice.visible).count(),
            1,
            "the barred one"
        );
        let run: Run = ask(
            &mut sample,
            &Call::ReadPlan {
                plan: "morning".into(),
                started: None,
            },
        );
        assert!(!run.output.is_empty());
        assert_eq!(sample.answer(&Call::Export { next: None }, &[]), None);
    }
}
