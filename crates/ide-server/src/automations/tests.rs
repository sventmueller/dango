use std::path::Path;

use ide_automations::{Moment, Schedule};
use ide_core::testing::{Scratch, eventually};
use ide_server_agents::testing::{WAIT, limited_claude, login};

use super::*;

struct Served {
    hub: Arc<Hub>,
    workspace: String,
    dir: Scratch,
}

impl Served {
    fn new(name: &str, trusted: bool) -> Served {
        let dir = Scratch::new(name);
        let hub = Hub::new("9.9.9", |_| {});
        let workspace = hub.tabs().list_for_test(dir.path(), trusted);
        (hub.agents()).assume_login_environment(login(&dir.path().join("config")));
        start(&hub, dir.path().join("server-automations.json"));
        Served { hub, workspace, dir }
    }

    fn set(&self, id: &str, work: Work) {
        let automation = Automation {
            id: id.into(),
            name: format!("Nightly {id}"),
            workspace: self.workspace.clone(),
            work,
            schedule: Schedule::Day {
                at: Moment::of(3, 0),
                days: Vec::new(),
            },
            on: true,
        };
        answer(&self.hub, Call::Set { automation }).expect("taken");
    }

    fn start(&self, id: &str) -> Result<Content, Refusal> {
        let call = Call::Run {
            id: id.into(),
            once: "r-1".into(),
        };
        answer(&self.hub, call)
    }

    fn last(&self, id: &str) -> Option<Run> {
        self.hub.automations().state().book.last(id).cloned()
    }

    /// The run of `id`, once it ended.
    fn ended(&self, id: &str) -> Run {
        eventually(WAIT, "the run to end", || {
            self.last(id).is_some_and(|run| !run.is_running())
        });
        self.last(id).expect("ran")
    }

    /// The run of `id` started now, once it ended.
    fn run(&self, id: &str) -> Run {
        self.start(id).expect("runs");
        self.ended(id)
    }
}

fn script(text: &str) -> Work {
    Work::Script {
        text: text.into(),
        again_at_limit: false,
    }
}

#[test]
fn a_script_runs_in_its_workspace_and_its_end_and_output_are_kept() {
    let served = Served::new("automation-script", true);
    served.set("ok", script("pwd; echo to stderr >&2"));
    let done = served.run("ok");
    assert_eq!(done.outcome, Outcome::Done);
    let mut printed = done.output.lines();
    let folder = printed.next().map(Path::new).expect("a folder");
    assert_eq!(folder.canonicalize().ok(), served.dir.path().canonicalize().ok());
    assert_eq!(printed.next(), Some("to stderr"));
    served.set("own", script("#!/usr/bin/env -S sh -e\nfalse\necho never"));
    let failed = served.run("own");
    assert_eq!(failed.outcome, Outcome::Failed);
    assert!(
        failed.output.contains('1') && !failed.output.contains("never"),
        "{}",
        failed.output
    );
    assert!(served.hub.automations().scripts().is_empty());
}

#[test]
fn a_running_script_is_told_and_not_started_twice() {
    let served = Served::new("automation-busy", true);
    served.set("long", script("while [ ! -e go ]; do sleep 0.05; done"));
    served.start("long").expect("runs");
    assert_eq!(served.hub.automations().scripts(), ["Nightly long"]);
    assert!(
        served
            .hub
            .everything_running()
            .names
            .contains(&"Nightly long".to_owned())
    );
    assert!(served.start("long").is_err_and(|why| why.is(refusal::RUNNING)));
    std::fs::write(served.dir.path().join("go"), "").expect("written");
    assert_eq!(served.ended("long").outcome, Outcome::Done);
}

#[test]
fn nothing_runs_in_a_folder_nobody_trusts_and_what_is_gone_is_said() {
    let served = Served::new("automation-untrusted", false);
    served.set("ok", script("touch ran"));
    let skipped = served.run("ok");
    assert_eq!(
        (skipped.outcome, skipped.output.as_str()),
        (Outcome::Skipped, place::not_trusted())
    );
    assert!(!served.dir.path().join("ran").exists());
    assert!(served.start("other").is_err_and(|why| why.is(refusal::GONE)));
    let elsewhere = Automation {
        workspace: "gone".into(),
        id: "x".into(),
        name: "X".into(),
        work: script("true"),
        schedule: Schedule::Minutes { count: 5 },
        on: true,
    };
    let refused = answer(&served.hub, Call::Set { automation: elsewhere });
    assert!(refused.is_err_and(|why| why.is(refusal::GONE)));
}

#[test]
fn what_is_due_starts_by_itself() {
    let served = Served::new("automation-due", true);
    served.set("ok", script("echo ran"));
    {
        let automations = served.hub.automations();
        let mut state = automations.state();
        // As if it had been set before three o'clock yesterday.
        let mut book = Book::default();
        let automation = state.book.listed(0).automations.remove(0).automation;
        book.set(automation, now() - 24 * 60 * 60 - 60).expect("taken");
        state.book = book;
        automations.changed.notify_all();
    }
    assert_eq!(served.ended("ok").outcome, Outcome::Done);
}

#[test]
fn a_prompt_works_in_a_tab_whose_end_is_told_and_which_the_next_run_replaces() {
    let served = Served::new("automation-prompt", true);
    let mut claude = limited_claude(served.dir.path());
    claude.env = login(&served.dir.path().join("second"));
    served.hub.work().use_stand_in(claude);
    served.set(
        "report",
        Work::Prompt {
            agent: "claude".into(),
            text: "report".into(),
            mode: Some("acceptEdits".into()),
        },
    );
    let first = served.run("report");
    assert_eq!((first.outcome, first.output.as_str()), (Outcome::Done, "done"));
    let tab = first.tab.expect("a tab");
    let (_, shown) = served.hub.tabs().tab(&tab).expect("stays to be read");
    assert_eq!(shown.title, "Nightly report");
    let second = served.run("report");
    assert_eq!(second.outcome, Outcome::Done);
    assert!(served.hub.tabs().tab(&tab).is_none(), "nobody wrote in it");
    let tab = second.tab.expect("a tab");
    crate::tab_calls::close(served.hub.work(), &tab, &crate::origin::local());
}
