use super::*;
use crate::Work;

fn automation(id: &str) -> Automation {
    Automation {
        id: id.into(),
        name: "Backup".into(),
        workspace: "w1".into(),
        work: Work::Script {
            text: "true".into(),
            again_at_limit: false,
        },
        schedule: Schedule::Minutes { count: 10 },
        on: true,
        most_minutes: None,
    }
}

#[test]
fn interrupted_runs_count_once_across_restarts() {
    let dir = ide_core::testing::Scratch::new("automation-interruptions");
    let file = dir.path().join("book.json");
    let mut book = Book::open(file.clone(), 0).unwrap();
    book.set(automation("a"), 0).unwrap();
    for n in 1..=3 {
        book.begin("a", n).unwrap();
        let mut notices = Vec::new();
        book = Book::open_reporting(file.clone(), n + 1, |id, _| notices.push(id.to_owned())).unwrap();
        assert_eq!(notices.len(), usize::from(n == 3));
        assert_eq!(book.last("a").unwrap().ended, Some(n + 1));
        book = Book::open(file.clone(), n + 2).unwrap();
        assert_eq!(u64::from(book.kept[0].failed), n);
        assert_eq!(book.next().is_none(), n == 3);
        assert_eq!(book.listed(0).automations[0].needs.len(), 1);
    }
}

#[test]
fn one_that_is_due_runs_once_and_is_due_again_later() {
    let mut book = Book::default();
    book.set(automation("a"), 1000).unwrap();
    assert_eq!(book.next(), Some(1600));
    assert!(book.take_due(1599).is_empty());
    assert_eq!(book.take_due(1600).len(), 1);
    assert_eq!(book.next(), Some(2200));
    assert!(book.take_due(2200).is_empty(), "the last run still works");
    assert_eq!(book.next(), Some(2800));
    assert!(book.begin("a", 2300).is_none());
    book.end("a", (1600, 2400), Ending::done("ok"));
    assert_eq!(
        book.last("a").map(|run| (run.outcome, run.ended)),
        Some((Outcome::Done, Some(2400)))
    );
    let (_, before) = book.begin("a", 2500).unwrap();
    assert_eq!(before.map(|run| run.output), Some("ok".into()));
    book.end("a", (1600, 2600), Ending::failed("an earlier run"));
    assert!(book.last("a").unwrap().is_running());
}

#[test]
fn a_time_missed_while_the_server_was_down_is_made_up_once_and_a_cut_off_run_failed() {
    let dir = ide_core::testing::Scratch::new("automations-book");
    let file = dir.path().join("automations.json");
    let mut book = Book::open(file.clone(), 1000).unwrap();
    book.set(automation("a"), 1000).unwrap();
    book.set(automation("b"), 1000).unwrap();
    assert_eq!(book.switch("b", false, 1100), Ok(true));
    assert_eq!(book.switch("c", false, 1100), Ok(false));
    book.take_due(1600);
    let mut book = Book::open(file, 90_000).unwrap();
    assert_eq!(book.last("a").map(|run| run.outcome), Some(Outcome::Failed));
    assert_eq!(
        book.take_due(90_000).len(),
        1,
        "not one for each missed time, nor one that is off"
    );
    assert_eq!(book.next(), Some(90_600));
    book.remove("a");
    assert_eq!(book.listed(60).automations.len(), 1);
}

#[test]
fn a_change_of_the_text_keeps_when_it_is_due_and_nonsense_is_refused() {
    let mut book = Book::default();
    book.set(automation("a"), 1000).unwrap();
    let mut renamed = automation("a");
    renamed.name = " Nightly ".into();
    book.set(renamed, 1500).unwrap();
    let listed = book.listed(0);
    assert_eq!(listed.automations[0].next, Some(1600));
    assert_eq!(listed.automations[0].automation.name, "Nightly");
    let changed = |change: fn(&mut Automation)| {
        let mut automation = automation("a");
        change(&mut automation);
        automation
    };
    let unnamed = changed(|a| a.name = " ".into());
    assert_eq!(book.set(unnamed, 1500), Err(NotSet::Unnamed));
    assert_eq!(book.set(changed(|a| a.id = "../x".into()), 1500), Err(NotSet::Unnamed));
    assert_eq!(book.set(changed(|a| a.work = Work::Unknown), 1500), Err(NotSet::Work));
    let never = changed(|a| a.schedule = Schedule::Unknown);
    assert_eq!(book.set(never, 1500), Err(NotSet::Schedule));
}

#[test]
fn a_single_time_runs_once_and_switches_itself_off() {
    let mut book = Book::default();
    let once = |time| Automation {
        schedule: Schedule::Once { time },
        ..automation("a")
    };
    assert_eq!(book.set(once(900), 1000), Err(NotSet::Past));
    book.set(once(2000), 1000).unwrap();
    book.pause(true, 1500);
    assert_eq!((book.next(), book.take_due(2100).len()), (None, 0));
    book.pause(false, 2200);
    assert_eq!(book.take_due(2200).len(), 1, "made up after the pause");
    assert!(!book.listed(0).automations[0].automation.on);
    assert_eq!(book.switch("a", true, 2300), Err(NotSet::Past));
}

#[test]
fn one_that_keeps_failing_is_switched_off_until_the_user_switches_it_on() {
    let mut book = Book::default();
    book.set(automation("a"), 1000).unwrap();
    let mut run = |now, ending| {
        book.begin("a", now).unwrap();
        book.end("a", (now, now + 1), ending)
    };
    assert!(!run(1100, Ending::failed("")) && !run(1200, Ending::failed("")));
    assert!(!run(1300, Ending::done("")), "counts from the start again");
    assert!(!run(1400, Ending::failed("")) && !run(1410, Ending::skipped("")));
    assert!(!run(1415, Ending::held("")), "its order still waits");
    assert!(run(1420, Ending::failed("")));
    assert!(book.listed(0).automations[0].gave_up);
    assert_eq!(book.next(), None);
    assert_eq!(book.switch("a", true, 1500), Ok(true));
    assert!(!book.listed(0).automations[0].gave_up);
}

#[test]
fn the_inbox_holds_what_a_run_wants_until_it_is_seen_or_settled() {
    let mut book = Book::default();
    book.set(automation("a"), 1000).unwrap();
    let mut run = |now, ending| {
        book.begin("a", now).unwrap();
        book.end("a", (now, now + 1), ending);
    };
    run(1100, Ending::failed("first"));
    run(1200, Ending::failed("second"));
    run(1300, Ending::found("a stale branch"));
    run(1400, Ending::done("nothing"));
    let needs = |book: &Book| -> Vec<(u64, Option<Need>)> {
        let needs = &book.listed(0).automations[0].needs;
        needs.iter().map(|run| (run.started, run.need)).collect()
    };
    assert_eq!(
        needs(&book),
        [(1300, Some(Need::Finding))],
        "what works now failed before"
    );
    book.wants("a", 1300, None);
    assert!(needs(&book).is_empty());
}

#[test]
fn mixed_results_count_once_and_keep_the_error_after_acceptance() {
    let mut book = Book::default();
    book.set(automation("a"), 0).unwrap();
    for n in 1..=3 {
        book.begin("a", n).unwrap();
        let mut end = Ending::failed("failure");
        end.need = Some(Need::Acceptance);
        book.end("a", (n, n + 1), end);
        assert!(!book.settle_orders("a", n, Some("failure".into())));
        assert_eq!(book.last("a").unwrap().need, Some(Need::Failure));
        assert_eq!(u64::from(book.kept[0].failed), n);
        assert_eq!(book.next().is_none(), n == 3);
    }
}

#[test]
fn a_run_with_orders_goes_on_after_the_server_ended() {
    let dir = ide_core::testing::Scratch::new("automations-orders");
    let file = dir.path().join("automations.json");
    let mut book = Book::open(file.clone(), 1000).unwrap();
    let work = Work::Issues { most: 2 };
    book.set(
        Automation {
            work,
            ..automation("a")
        },
        1000,
    )
    .unwrap();
    book.begin("a", 1100).unwrap();
    let order = RunOrder {
        id: "o1".into(),
        title: "Fix it".into(),
        server: None,
    };
    book.made("a", 1100, vec![order]);
    let mut book = Book::open(file, 1200).unwrap();
    assert!(book.last("a").unwrap().is_running());
    assert_eq!(book.with_orders().len(), 1);
    let accepts = Ending {
        need: Some(Need::Acceptance),
        ..Ending::done("")
    };
    book.end("a", (1100, 1300), accepts);
    assert_eq!(book.with_orders().len(), 1, "the user has not accepted it yet");
    book.wants("a", 1100, None);
    assert!(book.with_orders().is_empty());
    let too_many = Work::Issues { most: 21 };
    let too_many = Automation {
        work: too_many,
        ..automation("a")
    };
    assert_eq!(book.set(too_many, 1400), Err(NotSet::Work));
}

#[test]
fn the_runs_of_a_month_are_kept_and_an_older_file_is_read() {
    let dir = ide_core::testing::Scratch::new("automations-older");
    let file = dir.path().join("automations.json");
    let older = serde_json::json!([{
        "automation": automation("a"), "due": 5000,
        "last": Run::started(900).ended(950, Outcome::Done, "said".into()),
    }]);
    std::fs::write(&file, older.to_string()).unwrap();
    let mut book = Book::open(file.clone(), 1000).unwrap();
    assert_eq!(book.run("a", 900).map(|run| run.output.as_str()), Some("said"));
    for now in 1000..1040 {
        book.begin("a", now).unwrap();
        book.end("a", (now, now), Ending::done(""));
    }
    book.pause(true, 1100);
    let book = Book::open(file, 1200).unwrap();
    let runs = book.runs("a").unwrap().runs;
    assert_eq!((runs.len(), runs[0].started), (41, 1039));
    assert!(book.listed(0).paused);
}

#[test]
fn an_earlier_run_keeps_the_end_of_its_output_and_a_failure_all_of_it() {
    let mut book = Book::default();
    book.set(automation("a"), 0).unwrap();
    let long = "word\n".repeat(GLIMPSE);
    let run = |book: &mut Book, at: u64, ending: Ending| {
        book.begin("a", at).unwrap();
        book.end("a", (at, at), ending);
    };
    run(&mut book, 1, Ending::done(long.clone()));
    run(&mut book, 2, Ending::failed(&long));
    for at in 10..10 + RUNS as u64 {
        run(&mut book, at, Ending::done(long.clone()));
    }
    let kept = |book: &Book, at: u64| book.run("a", at).map(|run| run.output.len());
    assert!(kept(&book, 1).unwrap() <= GLIMPSE);
    assert_eq!(kept(&book, 2), kept(&book, 10));
    run(&mut book, KEPT_FOR + 3, Ending::done(""));
    assert_eq!(
        (kept(&book, 1), kept(&book, 2)),
        (None, None),
        "they are more than a month old"
    );
    assert!(kept(&book, 11).is_some(), "the latest stay however old they are");
}

#[test]
fn a_run_the_user_stopped_is_no_failure() {
    let mut book = Book::default();
    book.set(automation("a"), 0).unwrap();
    for at in 1..=GIVES_UP.into() {
        book.begin("a", at).unwrap();
        book.end("a", (at, at), Ending::stopped("stopped"));
    }
    let run = book.last("a").unwrap();
    assert!(!run.fails() && run.need.is_none());
    assert!(book.next().is_some(), "it stays on");
}

#[test]
fn the_end_of_an_output_starts_at_a_whole_line() {
    assert_eq!(tail("one\ntwo\nthree", 8), "three");
    assert_eq!(tail("short", 8), "short");
    assert_eq!(tail("äöüäöü", 3), "üäöü");
}

#[test]
fn one_that_waits_for_something_new_looks_but_does_not_run_and_waits_longer_after_a_failure() {
    let mut watching = automation("a");
    watching.work = serde_json::from_str(
        r#"{"kind": "connected", "text": "x", "model": "m", "sources": [{"connection": "c", "action": "a", "news": true}]}"#,
    )
    .unwrap();
    watching.schedule = Schedule::Minutes { count: 4 };
    let mut book = Book::default();
    assert_eq!(book.set(watching.clone(), 0), Err(NotSet::TooOften));
    watching.schedule = Schedule::Minutes { count: 5 };
    book.set(watching, 0).unwrap();
    assert!(book.take_looks(300).is_empty(), "nobody agreed yet");
    book.agree("a", "m".into(), 400);
    assert_eq!(book.next(), Some(400), "it looks at once");
    assert!(book.take_due(400).is_empty());
    assert_eq!(book.take_looks(400).len(), 1);
    assert!(book.last("a").is_none());
    book.begin("a", 410).unwrap();
    assert!(book.take_looks(700).is_empty(), "it runs");
    book.end("a", (410, 800), Ending::failed("no model"));
    assert_eq!(book.next(), Some(800 + 3600));
}

struct Drawer(std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>);

impl Shelf for Drawer {
    fn read(&self) -> std::io::Result<Option<Vec<u8>>> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn write(&self, content: &[u8]) -> std::io::Result<()> {
        *self.0.lock().unwrap() = Some(content.to_vec());
        Ok(())
    }
}

#[test]
fn a_shelf_keeps_reminders_which_are_made_up_after_the_server_was_down() {
    let drawer = std::sync::Arc::default();
    let open = |now| Book::on_shelf(Box::new(Drawer(std::sync::Arc::clone(&drawer))), now, |_, _| {}).unwrap();
    let mut book = open(1000);
    let reminder = Automation {
        work: Work::Reminder {
            text: "Call Ann".into(),
            private: false,
        },
        schedule: Schedule::Once { time: 2000 },
        ..automation("r")
    };
    book.set(reminder, 1000).unwrap();
    let mut book = open(5000);
    assert_eq!(book.take_due(5000).len(), 1);
    assert!(!book.listed(0).automations[0].waits, "a reminder needs no consent");
}

#[test]
fn a_brief_reads_something_and_never_waits_for_a_stranger() {
    let brief = |change: fn(&mut crate::Brief)| {
        let mut brief = crate::Brief {
            text: "Sum up".into(),
            projects: true,
            ..crate::Brief::default()
        };
        change(&mut brief);
        Work::Brief(brief).is_valid()
    };
    assert!(brief(|_| {}));
    assert!(!brief(|brief| brief.projects = false));
    assert!(!brief(|brief| {
        brief.sources = vec![crate::Source {
            connection: "c".into(),
            action: "a".into(),
            arguments: serde_json::Map::new(),
            news: true,
        }];
    }));
}

fn watching(schedule: Schedule) -> Automation {
    let work = r#"{"kind": "connected", "text": "x", "model": "m", "sources": [{"connection": "c", "action": "a", "news": true}]}"#;
    Automation {
        work: serde_json::from_str(work).unwrap(),
        schedule,
        ..automation("a")
    }
}

fn daily() -> Automation {
    watching(Schedule::Day {
        at: crate::Moment::of(18, 0),
        days: Vec::new(),
    })
}

#[test]
fn a_daily_one_finds_out_at_once_what_is_there_and_never_runs_early() {
    let mut book = Book::default();
    book.set(daily(), 1000).unwrap();
    let due = book.next().unwrap();
    assert!(due > 1000 && book.take_beginnings(1000).is_empty(), "nobody agreed yet");
    book.agree("a", "m".into(), 1000);
    assert_eq!(book.next(), Some(1000));
    assert!(book.take_looks(1000).is_empty(), "a look may start a run");
    assert_eq!(book.take_beginnings(1000), [daily()]);
    assert_eq!(
        book.next(),
        Some(due.min(1300)),
        "once more, as the service may be away"
    );
    book.has_begun(&daily());
    assert_eq!(book.next(), Some(due));

    book.agree("a", "m".into(), 2000);
    assert_eq!((book.take_looks(2000).len(), book.take_beginnings(2000).len()), (0, 1));
    book.has_begun(&daily());
    book.switch("a", false, 2100).unwrap();
    assert_eq!(book.next(), None);
    book.pause(true, 2150);
    book.switch("a", true, 2200).unwrap();
    assert_eq!(book.next(), Some(2200), "also while every schedule is held");
    book.has_begun(&daily());
    book.pause(false, 2300);
    assert_eq!(book.next(), daily().schedule.next(2200));
}

#[test]
fn a_plain_file_holds_no_agreement_and_a_shelf_does() {
    let dir = ide_core::testing::Scratch::new("automations-agreed");
    let file = dir.path().join("automations.json");
    let mut book = Book::open(file.clone(), 1000).unwrap();
    book.set(daily(), 1000).unwrap();
    book.agree("a", "m".into(), 1000);
    let marks = book.marks().clone();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("agreed"));
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for forge in [
        |kept: &mut serde_json::Value| kept["agreed"] = serde_json::json!({"a": "m"}),
        |kept: &mut serde_json::Value| kept["automations"][0]["agreed"] = "m".into(),
    ] {
        let mut forged = kept.clone();
        forge(&mut forged);
        std::fs::write(&file, forged.to_string()).unwrap();
        assert_eq!(Book::open(file.clone(), 1100).unwrap().agreed("a"), None);
    }
    let mut book = Book::open(file, 1200).unwrap();
    book.remember(marks);
    assert_eq!(book.agreed("a"), Some("m"));
    let mut changed = daily();
    changed.name = "Other".into();
    book.set(changed, 1300).unwrap();
    assert!(book.marks().is_empty());

    let drawer = std::sync::Arc::default();
    let open = || Book::on_shelf(Box::new(Drawer(std::sync::Arc::clone(&drawer))), 1000, |_, _| {}).unwrap();
    let mut book = open();
    book.set(daily(), 1000).unwrap();
    book.agree("a", "m".into(), 1000);
    assert_eq!(open().agreed("a"), Some("m"));
}
