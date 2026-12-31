use ide_automations::{Automation, Moment, Outcome, RunOrder, Schedule, Work};
use ide_companion::{CiEnd, CiSummary};

use super::*;

fn session(kind: Kind, id: &str, status: Status) -> Session {
    Session {
        id: id.into(),
        workspace: "p-w1".into(),
        kind,
        title: id.into(),
        detail: String::new(),
        status,
        agent: (kind != Kind::Terminal).then(|| "claude".into()),
        finished: 0,
        thread: None,
        command: None,
        tab: None,
    }
}

fn thread(tab: &str, thread: &str, status: Status) -> Session {
    Session {
        tab: Some(tab.into()),
        thread: Some(thread.into()),
        ..session(Kind::Agent, tab, status)
    }
}

fn order(id: &str, status: Status) -> Session {
    session(Kind::Order, &format!("p-w1-order-{id}"), status)
}

fn project(sessions: Vec<Session>) -> Project {
    let shown = serde_json::json!({
        "id": "p-w1", "name": "App", "path": "~/app", "mac": "Mac", "remote": null,
    });
    Project {
        id: "w1".into(),
        name: "App".into(),
        shown: serde_json::from_value(shown).expect("a workspace"),
        sessions,
    }
}

fn automation(id: &str, runs: &[Run]) -> ListedAutomation {
    ListedAutomation {
        automation: Automation {
            id: id.into(),
            name: format!("Nightly {id}"),
            workspace: "w1".into(),
            work: Work::Unknown,
            schedule: Schedule::Day {
                at: Moment::of(3, 0),
                days: Vec::new(),
            },
            on: true,
            most_minutes: None,
        },
        next: None,
        last: runs.first().cloned(),
        gave_up: false,
        needs: runs.iter().filter(|run| run.need.is_some()).cloned().collect(),
        waits: false,
        mark: None,
    }
}

fn listed(automations: Vec<ListedAutomation>) -> AutomationList {
    AutomationList {
        offset: 0,
        automations,
        agents: Vec::new(),
        paused: false,
        orders: true,
        sessions: false,
    }
}

fn wants(started: u64, need: Need) -> Run {
    Run {
        need: Some(need),
        ..Run::started(started)
    }
}

fn whys(overview: &CentralOverview) -> Vec<(&str, WaitsFor)> {
    overview
        .waiting
        .iter()
        .map(|entry| (entry.id.as_str(), entry.why))
        .collect()
}

fn ran(overview: &CentralOverview) -> Vec<(&str, RunningKind)> {
    overview
        .running
        .iter()
        .map(|entry| (entry.id.as_str(), entry.what))
        .collect()
}

#[test]
fn threads_and_orders_stand_with_what_they_wait_for_and_since_when() {
    let app = project(vec![
        thread("t1", "c1", Status::Waiting),
        thread("t2", "c2", Status::Running),
        thread("t3", "c3", Status::Idle),
        order("o-1", Status::Waiting),
        order("o-2", Status::Failed),
        session(Kind::Terminal, "p-t9", Status::Running),
    ]);
    let fact = |why, since| Fact {
        why,
        since: Some(since),
    };
    let facts = Facts {
        threads: [
            ("c1".to_owned(), fact(WaitsFor::Approval, 10)),
            ("c2".to_owned(), fact(WaitsFor::Unknown, 20)),
        ]
        .into(),
        orders: [
            (("w1".to_owned(), "o-1".to_owned()), fact(WaitsFor::Acceptance, 30)),
            (("w2".to_owned(), "o-2".to_owned()), fact(WaitsFor::Acceptance, 40)),
        ]
        .into(),
    };
    let overview = build(&[app], &facts, &listed(Vec::new()));
    assert_eq!(
        whys(&overview),
        [
            ("tab:t1", WaitsFor::Approval),
            ("order:w1:o-1", WaitsFor::Acceptance),
            ("order:w1:o-2", WaitsFor::Failure)
        ]
    );
    let since: Vec<_> = overview.waiting.iter().map(|entry| entry.since).collect();
    assert_eq!(
        since,
        [Some(10), Some(30), None],
        "that of another project's order counts for nothing"
    );
    assert_eq!(
        ran(&overview),
        [("tab:t2", RunningKind::Thread)],
        "no terminal, which runs for good"
    );
    let place = &overview.running[0].place;
    assert_eq!((place.workspace.as_str(), place.project.as_str()), ("w1", "App"));
    assert_eq!(
        (place.tab.as_deref(), place.thread.as_deref()),
        (Some("t2"), Some("c2"))
    );
    assert_eq!(overview.running[0].since, Some(20));
}

#[test]
fn a_run_and_its_thread_or_orders_stand_there_once() {
    let app = project(vec![
        thread("t1", "c1", Status::Waiting),
        thread("t2", "c2", Status::Running),
        order("o-1", Status::Waiting),
        order("o-2", Status::Running),
    ]);
    let asks = Run {
        tab: Some("t1".into()),
        ..wants(100, Need::Question)
    };
    let works = Run {
        tab: Some("t2".into()),
        ..Run::started(200)
    };
    let made = |id: &str| RunOrder {
        id: id.into(),
        title: id.into(),
        server: None,
    };
    let both = Run {
        orders: vec![made("o-1"), made("o-2")],
        ..wants(300, Need::Acceptance)
    };
    let automations = listed(vec![
        automation("asks", &[asks]),
        automation("works", &[works]),
        automation("orders", &[both]),
    ]);
    let overview = build(&[app], &Facts::default(), &automations);
    assert_eq!(overview.waiting.len(), 2, "{:?}", overview.waiting);
    assert_eq!(overview.running.len(), 2, "{:?}", overview.running);
    let of = |place: &EntryPlace| place.automation.as_ref().map(|of| (of.automation.clone(), of.run));
    let named: Vec<_> = overview.waiting.iter().map(|entry| of(&entry.place)).collect();
    assert_eq!(
        named,
        [Some(("asks".into(), Some(100))), Some(("orders".into(), Some(300)))]
    );
    let named: Vec<_> = overview.running.iter().map(|entry| of(&entry.place)).collect();
    assert_eq!(
        named,
        [Some(("works".into(), Some(200))), Some(("orders".into(), Some(300)))]
    );
}

#[test]
fn a_finding_stands_beside_its_thread_and_what_asks_comes_first() {
    let app = project(vec![thread("t1", "c1", Status::Waiting)]);
    let found = Run {
        tab: Some("t1".into()),
        output: "Looked.\nRESULT: x".into(),
        ended: Some(150),
        outcome: Outcome::Done,
        ..wants(100, Need::Finding)
    };
    let failed = Run {
        output: "one\ntwo\n\n".into(),
        ended: Some(260),
        outcome: Outcome::Failed,
        ..wants(200, Need::Failure)
    };
    let mut new = automation("new", &[]);
    new.waits = true;
    new.next = Some(5);
    let automations = listed(vec![
        automation("found", &[found]),
        automation("failed", &[failed]),
        new,
    ]);
    let overview = build(&[app], &Facts::default(), &automations);
    assert_eq!(
        whys(&overview),
        [
            ("tab:t1", WaitsFor::Question),
            ("agree:new", WaitsFor::Approval),
            ("run:failed:200", WaitsFor::Failure),
            ("run:found:100", WaitsFor::Finding),
        ]
    );
    let failed = &overview.waiting[2];
    assert_eq!((failed.detail.as_str(), failed.since), ("two", Some(260)));
    assert!(overview.next.is_empty(), "nothing runs before the user agreed");
}

#[test]
fn a_script_runs_as_itself_and_the_next_times_come_in_their_order() {
    let mut late = automation("late", &[Run::started(7)]);
    late.next = Some(900);
    let mut soon = automation("soon", &[]);
    soon.next = Some(300);
    let mut off = automation("off", &[]);
    (off.next, off.automation.on) = (Some(100), false);
    let mut elsewhere = automation("elsewhere", &[Run::started(8)]);
    (elsewhere.next, elsewhere.automation.workspace) = (Some(1), "hidden".into());
    let mut automations = listed(vec![late, soon, off, elsewhere]);
    let app = [project(Vec::new())];
    let overview = build(&app, &Facts::default(), &automations);
    assert_eq!(ran(&overview), [("run:late:7", RunningKind::Automation)]);
    let next: Vec<_> = overview
        .next
        .iter()
        .map(|entry| (entry.id.as_str(), entry.due))
        .collect();
    assert_eq!(next, [("next:soon", 300), ("next:late", 900)]);
    automations.paused = true;
    assert!(build(&app, &Facts::default(), &automations).next.is_empty());
}

#[test]
fn a_failed_pipeline_waits_as_its_project() {
    let mut app = project(Vec::new());
    app.shown.ci = Some(CiSummary {
        status: Status::Failed,
        end: CiEnd::Success,
        text: "2 of 5 jobs failed".into(),
    });
    let overview = build(&[app], &Facts::default(), &listed(Vec::new()));
    assert_eq!(whys(&overview), [("ci:w1", WaitsFor::Failure)]);
    assert_eq!(overview.waiting[0].detail, "2 of 5 jobs failed");
}

#[test]
fn a_clock_read_twice_changes_nothing() {
    let of = |since| CentralOverview {
        running: vec![RunningEntry {
            id: "order:w1:o-1".into(),
            what: RunningKind::Order,
            title: String::new(),
            detail: String::new(),
            agent: None,
            since: Some(since),
            place: EntryPlace::default(),
        }],
        ..CentralOverview::default()
    };
    let mut again = of(101);
    steady(&mut again, &of(100));
    assert_eq!(again, of(100));
    let mut anew = of(200);
    steady(&mut anew, &of(100));
    assert_eq!(anew, of(200));
}
