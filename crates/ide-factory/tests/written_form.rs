//! What the types of names and missing names leave as it was: the bytes of the order log (E167) as earlier builds wrote
//! them, read and written again, and the starts of sessions, which no log entry names.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

mod support;

use ide_factory::Role;
use ide_factory::event::{Event, OpResult, Phase};
use ide_factory::evidence::{Bound, Manifest};
use ide_factory::fault::NO_BASE;
use ide_factory::ids::{CommitHash, RulesHash, StartId, TreeHash};
use ide_factory::log::read;
use ide_factory::{Condition, FailReason, InputKind, Order, OrderId, Stage, TakeOverBlocker};
use support::{App, WORKFLOW, rules};

/// The events of `order` as a log of version 1 holds them, one after the other.
fn log_of(events: &[&str]) -> String {
    let created = format!(
        r#"{{"event":"created","title":"Export","goal":"CSV","criteria":[],"options":{{"risk":{},"scope":[],"budget":null,"casting":{{}},"skip_spec_approval":false}},"base":{{"branch":"main","commit":"base0"}},"stage":"one"}}"#,
        serde_json::to_string(&ide_factory::options::RiskChoice::default()).expect("a choice serialises")
    );
    std::iter::once(created.as_str())
        .chain(events.iter().copied())
        .enumerate()
        .map(|(seq, event)| {
            format!(r#"{{"v":1,"order":"o1","seq":{seq},"at":{{"mono":{seq},"wall":{seq}}},"event":{event}}}"#) + "\n"
        })
        .collect()
}

#[test]
fn every_entry_with_a_name_reads_and_is_written_as_before() {
    let text = log_of(&[
        r#"{"event":"begun","op":"o1-1","action":{"action":"commit","branch":"order/o1","parent":"base0"},"pre":{"pre":"head","commit":"base0"},"target":{"target":"commit_with_trailer","branch":"order/o1","parent":"base0","operation":"o1-1"}}"#,
        r#"{"event":"finished","op":"o1-1","result":{"result":"committed","commit":"c1","tree":"t1"}}"#,
        r#"{"event":"begun","op":"o1-2","action":{"action":"merge_target","branch":"order/o1","head":"c1","target":"main"},"pre":{"pre":"head","commit":"c1"},"target":{"target":"branch_contains","branch":"order/o1","other":"main"}}"#,
        r#"{"event":"finished","op":"o1-2","result":{"result":"merged","head":"c2","tree":"t2","base":"base1","moved":true}}"#,
        r#"{"event":"begun","op":"o1-3","action":{"action":"reject_hunks","head":"c2","hunks":["src/lib.rs#2"]},"pre":{"pre":"head","commit":"c2"},"target":{"target":"hunks_reversed","head":"c2","hunks":["src/lib.rs#2"]}}"#,
        r#"{"event":"begun","op":"o1-4","action":{"action":"take_over","target":"main","head":"c2","expected":"base1"},"pre":{"pre":"head","commit":"base1"},"target":{"target":"branch_contains","branch":"main","other":"c2"}}"#,
        r#"{"event":"finished","op":"o1-4","result":{"result":"blocked","blocker":{"other_branch":"feature"}}}"#,
        r#"{"event":"condition","condition":{"condition":"waiting","why":{"reason":"take_over_blocked","blocker":{"other_branch":""}}}}"#,
        r#"{"event":"begun","op":"o1-5","action":{"action":"remove_checkpoints","threads":["o1-builder"]},"pre":{"pre":"nothing"},"target":{"target":"checkpoints_gone","threads":["o1-builder"]}}"#,
        r#"{"event":"begun","op":"o1-6","action":{"action":"remove_worktree","path":"/w/o1","branch":"order/o1"},"pre":{"pre":"nothing"},"target":{"target":"worktree_gone","path":"/w/o1"}}"#,
        r#"{"event":"begun","op":"o1-7","action":{"action":"push","branch":"order/o1","commit":"c2"},"pre":{"pre":"commit","commit":"c2"},"target":{"target":"remote_branch_at","branch":"order/o1","commit":"c2"}}"#,
        r#"{"event":"begun","op":"o1-8","action":{"action":"open_change","branch":"order/o1","base":"main","marker":"m1"},"pre":{"pre":"nothing"},"target":{"target":"change_for","branch":"order/o1","marker":"m1"}}"#,
        r#"{"event":"begun","op":"o1-9","action":{"action":"comment_issue","issue":7,"marker":"m1"},"pre":{"pre":"nothing"},"target":{"target":"issue_comment","issue":7,"marker":"m1"}}"#,
        r#"{"event":"frozen","dir":"/frozen/o1"}"#,
        r#"{"event":"phase","phase":{"phase":"starting","role":"builder","index":0}}"#,
        r#"{"event":"session_started","role":"builder","entry":{"agent":"claude"},"index":0,"vendor":"anthropic","session":"s1","resume":"thread-1","quota_unknown":false,"same_vendor":false}"#,
        r#"{"event":"accepted","fingerprint":"f1","rejected":["src/lib.rs#2"]}"#,
        r#"{"event":"rebased","base":"base1"}"#,
        r#"{"event":"head","commit":"c3","tree":"t3"}"#,
    ]);
    let log = read(&text);
    assert_eq!((log.entries.len(), log.stopped_at, log.newer), (20, None, false));
    let written: String = log
        .entries
        .iter()
        .map(|entry| entry.line().expect("entries serialise"))
        .collect();
    assert_eq!(written, text);
}

#[test]
fn a_missing_branch_or_commit_stays_the_empty_text() {
    let text = log_of(&[]).replace(
        r#""base":{"branch":"main","commit":"base0"}"#,
        r#""base":{"branch":"","commit":""}"#,
    );
    let log = read(&text);
    let order = Order::replay(&log.entries).expect("the order is there");
    assert_eq!((&order.base().branch, &order.base().commit), (&None, &None));
    assert_eq!(log.entries[0].line().expect("it serialises"), text);
    let blocked = OpResult::Blocked {
        blocker: TakeOverBlocker::OtherBranch(None),
    };
    assert_eq!(
        serde_json::to_string(&blocked).expect("it serialises"),
        r#"{"result":"blocked","blocker":{"other_branch":""}}"#
    );
}

#[test]
fn the_fingerprint_binds_the_same_text_as_before() {
    use sha2::{Digest, Sha256};
    let bound = Bound {
        tree: TreeHash::new("t1"),
        rules: RulesHash::new("r1"),
        base: CommitHash::new("b1"),
        manifest: Manifest::default(),
    };
    let text = r#"{"tree":"t1","rules":"r1","base":"b1","manifest":{"entries":[]}}"#;
    let hash: String = Sha256::digest(text).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(bound.fingerprint().as_str(), hash);
}

/// A start has no field in the log: an old log names it by the place of the entry that began waiting for it.
#[test]
fn an_old_log_names_a_start_by_the_place_of_its_entry() {
    let text = log_of(&[
        r#"{"event":"entered","station":"build"}"#,
        r#"{"event":"phase","phase":{"phase":"starting","role":"builder","index":0}}"#,
    ]);
    let order = Order::replay(&read(&text).entries).expect("the order is there");
    assert_eq!(
        order.phase(),
        Phase::Starting {
            role: Role::Builder,
            index: 0
        }
    );
    assert_eq!(order.awaited_start(), Some(StartId(2)));
    let failed = text
        + r#"{"v":1,"order":"o1","seq":3,"at":{"mono":3,"wall":3},"event":{"event":"session_failed","role":"builder","index":0,"readiness":READY}}"#
            .replace(
                "READY",
                &serde_json::to_string(&ide_factory::routing::Readiness::SignInFailed("expired".into()))
                    .expect("a readiness serialises"),
            )
            .as_str()
        + "\n"
        + r#"{"v":1,"order":"o1","seq":4,"at":{"mono":4,"wall":4},"event":{"event":"phase","phase":{"phase":"idle"}}}"#
        + "\n";
    let log = read(&failed);
    assert_eq!((log.entries.len(), log.stopped_at), (5, None));
    let order = Order::replay(&log.entries).expect("the order is there");
    assert_eq!((order.phase(), order.awaited_start()), (Phase::Idle, None));
}

#[test]
fn an_order_without_a_commit_to_start_from_stops_and_says_so() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    let id = OrderId("o1".into());
    app.send(InputKind::NewOrder {
        id: id.clone(),
        order: ide_factory::options::NewOrder {
            title: "Export".into(),
            goal: "Export the table as CSV.".into(),
            criteria: "- exports CSV\n".into(),
            ..Default::default()
        },
        base: ide_factory::event::BaseRef {
            branch: None,
            commit: None,
        },
        dirty: false,
    });
    app.settle();
    assert_eq!(app.asked("prepare_worktree"), 0);
    let Condition::Failed(FailReason::Effect { fault, .. }) = app.condition(&id) else {
        panic!("the order failed: {:?}", app.condition(&id))
    };
    assert_eq!(fault.code(), NO_BASE);
    app.assert_replays();
}

#[test]
fn a_result_that_does_not_fit_its_action_stops_the_order() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.hold.insert("prepare_worktree");
    let id = app.order("o1");
    app.settle();
    let op = read(&app.logs[&id])
        .entries
        .into_iter()
        .find_map(|entry| match entry.event {
            Event::Begun { op, .. } => Some(op),
            _ => None,
        })
        .expect("the worktree is asked for");
    app.send(InputKind::Done {
        order: id.clone(),
        op,
        result: OpResult::Removed,
    });
    app.settle();
    assert!(matches!(app.condition(&id), Condition::Failed(_)));
    assert_eq!(
        app.asked("prepare_worktree"),
        1,
        "it is not asked for again without end"
    );
}
