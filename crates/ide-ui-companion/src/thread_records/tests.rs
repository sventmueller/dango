use std::{rc::Rc, sync::Arc};

use ide_cloud::Fields;
use ide_companion::ThreadView;
use ide_thread::{Thread, ThreadId};

use super::*;
use crate::store::fake::Fake;
use crate::testing::stage;

/// What a session's record was built and written as, with the requests `waits` waiting.
fn written(revision: u64, waits: Vec<Wait>) -> Written {
    Written {
        key: None,
        hash: 5,
        revision,
        base: Some((revision, Arc::new(ThreadView::default()))),
        at: Instant::now(),
        saving: false,
        streaming: false,
        waits,
        masks: Masks::default(),
        shown: false,
    }
}

/// Request `record` of session `session`, a permission the notification answers when `ask`.
fn wait(record: &str, session: &str, ask: bool) -> Wait {
    Wait {
        record: record.to_owned(),
        title: "Workspace".to_owned(),
        text: format!("{record} waits"),
        session: session.to_owned(),
        ask: ask.then(|| (3, "once".to_owned(), "deny".to_owned())),
        token: "token".to_owned(),
    }
}

/// The key of a record built for session `session` from a thread of its own.
fn key(session: &str) -> (Arc<Thread>, Key) {
    let thread = Arc::new(Thread::new(ThreadId::from("t"), "claude", "/work"));
    let head = Head {
        session: session.to_owned(),
        workspace: "mac-1".to_owned(),
        title: "Fix".to_owned(),
        status: Status::Idle,
        reasons: false,
        declinable: Vec::new(),
        commands: Vec::new(),
    };
    let key = Key::new(&thread, head, ide_ui_agent::Settings::default(), "Workspace".to_owned());
    (thread, key)
}

fn linked() -> (crate::testing::Stage, Rc<State>, Arc<Fake>) {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    (stage, cx, fake)
}

fn field(fields: &Fields, key: &str) -> Option<Value> {
    fields
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.clone())
}

#[test]
fn a_change_without_the_link_writes_nothing_and_with_it_one_write_follows() {
    let cx = State::default();
    changed(&cx);
    assert!(!cx.threads.settle.pending());
    let (_stage, cx, _) = linked();
    changed(&cx);
    assert!(cx.threads.settle.pending());
    changed(&cx);
    assert!(cx.threads.settle.pending(), "a burst gathers into the write due");
}

#[test]
fn a_republish_builds_every_thread_again_and_keeps_its_notices() {
    let (_stage, cx, _) = linked();
    let (_thread, key) = key("s");
    let mut kept = written(7, vec![wait("wait-a", "s", false)]);
    kept.key = Some(key);
    cx.threads.written.borrow_mut().insert("s".to_owned(), kept);
    republish(&cx);
    let written = cx.threads.written.borrow();
    let again = &written["s"];
    assert!(again.key.is_none() && again.base.is_none() && again.hash == 0);
    assert_eq!(again.waits.len(), 1);
    assert!(cx.threads.settle.pending());
}

#[test]
fn the_records_of_a_closed_tab_go_and_its_writes_are_dropped() {
    let (_stage, cx, fake) = linked();
    cx.threads
        .written
        .borrow_mut()
        .insert("s".to_owned(), written(7, Vec::new()));
    cx.threads.batch.borrow_mut().push(Due {
        session: "s".to_owned(),
        revision: 8,
        records: vec![(tail_record("s"), "{}".to_owned())],
        urgent: false,
    });
    cx.threads.settle.changed(Instant::now(), SETTLE);
    publish(&cx);
    assert!(!cx.threads.settle.pending());
    assert!(cx.threads.written.borrow().is_empty() && cx.threads.open.borrow().is_empty());
    assert_eq!(fake.names("delete"), [thread_record("s"), tail_record("s")]);
    assert_eq!(
        cx.threads.batch.borrow().wait(Instant::now()),
        None,
        "nothing due any more"
    );
    assert!(fake.calls().iter().all(|call| call.priority == Priority::Bulk));
}

#[test]
fn a_waiting_request_is_told_once_and_its_notice_goes_once_it_was_answered() {
    let (_stage, cx, fake) = linked();
    let waits = vec![wait("wait-a", "s", false), wait("wait-b", "s", true)];
    cx.threads
        .written
        .borrow_mut()
        .insert("s".to_owned(), written(7, waits));
    let link = cx.link().unwrap();
    notify(&cx, link);
    let calls = fake.calls();
    let told: Vec<(&str, &str)> = (calls.iter())
        .map(|call| (call.kind.as_str(), call.name.as_str()))
        .collect();
    assert_eq!(told, [(WAIT_TYPE, "wait-a"), (ASK_TYPE, "wait-b")]);
    let plain = &calls[0].fields;
    assert_eq!(field(plain, WAIT_TEXT), Some(Value::Text("wait-a waits".into())));
    assert_eq!(field(plain, WAIT_SESSION), Some(Value::Text("s".into())));
    assert_eq!(field(plain, ASK_ENTRY), None);
    let ask = &calls[1].fields;
    assert_eq!(field(ask, ASK_ENTRY), Some(Value::Number(3.0)));
    assert_eq!(field(ask, ASK_ALLOW), Some(Value::Text("once".into())));
    assert_eq!(field(ask, ASK_DENY), Some(Value::Text("deny".into())));
    assert_eq!(field(ask, ASK_TOKEN), Some(Value::Text("token".into())));
    assert!(calls.iter().all(|call| call.priority == Priority::Control));
    notify(&cx, link);
    assert_eq!(fake.calls().len(), 2, "a notice being saved is not sent again");
    cx.threads.sending.borrow_mut().clear();
    cx.threads
        .waits
        .borrow_mut()
        .extend(["wait-a".to_owned(), "wait-b".to_owned()]);
    cx.threads.written.borrow_mut().get_mut("s").unwrap().waits.clear();
    notify(&cx, link);
    let mut deleted = fake.names("delete");
    deleted.sort();
    assert_eq!(deleted, ["wait-a", "wait-b"]);
    assert!(cx.threads.waits.borrow().is_empty());
}

#[test]
fn beyond_the_notifications_a_minute_one_notice_counts_the_requests_held_back() {
    let (_stage, cx, fake) = linked();
    let waits: Vec<Wait> = (0..crate::alerts::MOST + 2)
        .map(|n| wait(&format!("wait-{n}"), "s", false))
        .collect();
    cx.threads
        .written
        .borrow_mut()
        .insert("s".to_owned(), written(7, waits));
    let link = cx.link().unwrap();
    notify(&cx, link);
    assert_eq!(fake.names("save").len(), crate::alerts::MOST + 1);
    assert_eq!(cx.threads.held.borrow().len(), 2);
    let summary = cx.threads.summary.borrow().clone().unwrap();
    assert!(summary.starts_with("many-mac-"), "{summary}");
    let fields = fake.saved(&summary).unwrap();
    assert_eq!(field(&fields, WAIT_TITLE), Some(Value::Text("Test Mac".into())));
    let text = field(&fields, WAIT_TEXT).and_then(|text| text.text().map(str::to_owned));
    assert!(text.unwrap().contains('2'));
    cx.threads.written.borrow_mut().clear();
    notify(&cx, link);
    assert!(cx.threads.held.borrow().is_empty() && cx.threads.summary.borrow().is_none());
    assert_eq!(fake.names("delete"), [summary]);
}

#[test]
fn a_built_record_is_saved_with_its_tail_in_one_request() {
    let (_stage, cx, fake) = linked();
    let (_thread, key) = key("s");
    let built = |key: Key| Built {
        key,
        hash: 9,
        streaming: false,
        waits: Vec::new(),
        write: Some(Write {
            revision: 11,
            tail: "tail".to_owned(),
            thread: Some("whole".to_owned()),
            base: Some((11, Arc::new(ThreadView::default()))),
        }),
        masks: Masks::default(),
    };
    cx.threads.building.borrow_mut().insert("s".to_owned());
    built_one(&cx, "s", Some(built(key.clone())));
    assert!(cx.threads.building.borrow().is_empty());
    assert!(
        cx.threads.written.borrow().is_empty(),
        "a tab that closed meanwhile keeps nothing"
    );
    cx.threads.open.borrow_mut().insert("s".to_owned());
    built_one(&cx, "s", None);
    assert!(
        cx.threads.written.borrow().is_empty(),
        "a build that panicked is retried"
    );
    built_one(&cx, "s", Some(built(key)));
    {
        let written = cx.threads.written.borrow();
        let entry = &written["s"];
        assert!(entry.key.is_some() && entry.saving && !entry.streaming);
        assert_eq!((entry.hash, entry.revision), (9, 11));
        assert_eq!(entry.base.as_ref().map(|(revision, _)| *revision), Some(11));
    }
    let calls = fake.calls();
    let saved: Vec<(&str, &str, Priority)> = (calls.iter())
        .map(|call| (call.kind.as_str(), call.name.as_str(), call.priority))
        .collect();
    let (tail, thread) = (tail_record("s"), thread_record("s"));
    assert_eq!(
        saved,
        [
            (THREAD_TYPE, tail.as_str(), Priority::Bulk),
            (THREAD_TYPE, thread.as_str(), Priority::Bulk)
        ]
    );
    assert_eq!(
        field(&calls[1].fields, THREAD_FIELD),
        Some(Value::Private {
            text: "whole".into(),
            sealed: false
        })
    );
    assert!(!has_waits(&cx, "s") && !has_waits(&cx, "other"));
}

#[test]
fn a_write_waits_for_the_one_under_way_and_then_for_its_gap() {
    let (_stage, cx, fake) = linked();
    let due = |session: &str| Write {
        revision: 1,
        tail: format!("{session} tail"),
        thread: None,
        base: None,
    };
    super::due(&cx, "a", due("a"), true);
    assert_eq!(fake.calls().len(), 1);
    assert_eq!(
        fake.calls()[0].priority,
        Priority::Watched,
        "an urgent write goes first"
    );
    super::due(&cx, "b", due("b"), false);
    assert_eq!(fake.calls().len(), 1, "one request at a time");
    cx.threads.batch.borrow_mut().sent();
    flush(&cx);
    assert_eq!(fake.calls().len(), 1, "the next waits for its gap");
    assert!(cx.threads.flushing.get());
    flush(&cx);
    assert_eq!(fake.calls().len(), 1);
}

#[test]
fn a_failed_save_writes_the_whole_thread_again_and_an_older_one_changes_nothing() {
    let (_stage, cx, _) = linked();
    let mut saving = written(7, Vec::new());
    saving.saving = true;
    cx.threads.written.borrow_mut().insert("s".to_owned(), saving);
    saved(&cx, "s", 6, true);
    assert!(cx.threads.written.borrow()["s"].saving, "an older save is not this one");
    saved(&cx, "s", 7, true);
    {
        let written = cx.threads.written.borrow();
        assert!(!written["s"].saving && written["s"].base.is_some());
    }
    saved(&cx, "s", 7, false);
    let written = cx.threads.written.borrow();
    assert!(written["s"].base.is_none() && written["s"].hash == 0);
    assert!(cx.threads.settle.pending(), "and a round follows");
}

#[test]
fn a_revision_grows_past_the_last_and_tells_runs_apart_by_the_time() {
    let now = revision_after(None);
    assert!(now > 1_600_000_000_000, "milliseconds since 1970");
    assert!(revision_after(Some(0)) >= now);
    assert_eq!(revision_after(Some(u64::MAX - 1)), u64::MAX);
}

#[test]
fn records_an_earlier_run_left_go_unless_a_tab_or_a_notice_still_writes_them() {
    let (_stage, cx, fake) = linked();
    cx.threads
        .written
        .borrow_mut()
        .insert("s".to_owned(), written(7, Vec::new()));
    cx.threads.building.borrow_mut().insert("b".to_owned());
    cx.threads.waits.borrow_mut().insert("wait-kept".to_owned());
    let names = [
        thread_record("s"),
        tail_record("s"),
        thread_record("b"),
        thread_record("old"),
        "wait-kept".to_owned(),
        "wait-old".to_owned(),
    ];
    swept(&cx, names.to_vec());
    assert_eq!(fake.names("delete"), [thread_record("old"), "wait-old".to_owned()]);
    swept(&State::default(), names.to_vec());
    assert_eq!(fake.names("delete").len(), 2);
}

#[test]
fn a_record_the_sweep_removed_after_a_tab_wrote_it_is_written_whole_again() {
    let (_stage, cx, _) = linked();
    cx.threads
        .written
        .borrow_mut()
        .insert("s".to_owned(), written(7, Vec::new()));
    unswept(&cx, &thread_record("old"));
    assert!(cx.threads.written.borrow()["s"].base.is_some());
    assert!(!cx.threads.settle.pending());
    unswept(&cx, &tail_record("s"));
    assert!(cx.threads.written.borrow()["s"].base.is_none());
    assert!(cx.threads.settle.pending(), "and a round follows");
}

#[test]
fn the_sweep_looks_for_threads_waits_and_asks() {
    let (_stage, cx, fake) = linked();
    fake.holds(THREAD_TYPE, &thread_record("mac-1-2"), Vec::new());
    sweep(cx.link().unwrap());
    let kinds: Vec<(&str, String, Priority)> = (fake.calls().into_iter())
        .map(|call| (call.op, call.kind, call.priority))
        .collect();
    assert_eq!(
        kinds,
        [THREAD_TYPE, WAIT_TYPE, ASK_TYPE].map(|kind| ("query", kind.to_owned(), Priority::Bulk))
    );
}

#[test]
fn app_nap_stays_off_while_an_agent_waits_and_comes_back_once_the_hold_ran_out() {
    let threads = Threads::default();
    release_awake(&threads);
    hold_awake(&threads);
    let until = threads.awake_until.get().unwrap();
    assert!(until > Instant::now());
    hold_awake(&threads);
    assert!(
        threads.awake_until.get().unwrap() >= until,
        "a second wait renews the hold"
    );
    release_awake(&threads);
    assert!(threads.awake_until.get().is_some(), "the hold has not run out");
    threads.awake_until.set(Some(Instant::now()));
    release_awake(&threads);
    assert!(threads.awake_until.get().is_none());
}

#[test]
fn a_record_due_when_the_link_went_is_written_once_the_link_is_back() {
    let (_stage, cx, fake) = linked();
    let mut waiting = written(1, Vec::new());
    waiting.saving = true;
    cx.threads.written.borrow_mut().insert("s".to_owned(), waiting);
    let write = Write {
        revision: 1,
        tail: "{}".to_owned(),
        thread: None,
        base: None,
    };
    cx.writer.borrow_mut().connected();
    due(&cx, "s", write, true);
    assert!(!fake.names("save").contains(&tail_record("s")));

    cx.writer.borrow_mut().settled(false);
    republish(&cx);
    let sent = fake.names("save").contains(&tail_record("s"));
    let saving = cx.threads.written.borrow()["s"].saving;
    assert!(
        sent || !saving,
        "nothing sends the record due, and `saving` keeps it from being built again"
    );
}
