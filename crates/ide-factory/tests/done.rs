//! The end of an order: why G2 is asked again after a take-over found another state, the reports the take-over keeps,
//! the done order's place in the panel and deleting it, and the cleanup after an abort.

mod support;

use ide_factory::effect::Effect;
use ide_factory::effect::{AppEffect, OperationEffect};
use ide_factory::event::OpResult;
use ide_factory::evidence::Invalidation;
use ide_factory::fault::{Fault, FaultKind};
use ide_factory::ids::{CommitHash, TreeHash};
use ide_factory::panel::Panel;
use ide_factory::{Condition, InputKind, OrderId, Refused, Stage, Station, WaitReason};
use support::{App, WORKFLOW, rules};

fn app() -> App {
    App::new(Stage::One, rules(WORKFLOW))
}

fn kept_reports(app: &App, id: &OrderId) -> Option<Vec<String>> {
    app.effects.iter().find_map(|effect| match effect {
        Effect::Operation(OperationEffect::RemoveWorktree { order, reports, .. }) if order == id => {
            Some(reports.clone())
        }
        _ => None,
    })
}

#[test]
fn a_take_over_onto_another_state_says_why_g2_is_asked_again() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    assert_eq!(
        app.get(&id).acceptance().reacceptance(),
        None,
        "the first G2 needs no reason"
    );
    app.merges.push_back(OpResult::Merged {
        head: CommitHash::new("m1"),
        tree: TreeHash::new("tm1"),
        base: CommitHash::new("base1"),
        moved: true,
    });
    app.identical = false;
    app.accept(&id);
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    assert_eq!(app.get(&id).acceptance().reacceptance(), Some(Invalidation::Base));
    app.assert_replays();
    app.accept(&id);
    app.settle();
    assert_eq!(app.station(&id), Station::Done);
    assert_eq!(app.get(&id).acceptance().reacceptance(), None);
}

#[test]
fn the_take_over_names_the_reports_to_keep_and_an_abort_keeps_none() {
    let mut app = app();
    let scope = || vec!["src/**".to_string(), "docs/review.md".to_string()];
    let id = app.order_with("o1", |o| o.scope = scope());
    app.settle();
    app.accept(&id);
    app.settle();
    assert_eq!(app.station(&id), Station::Done);
    assert_eq!(kept_reports(&app, &id), Some(vec!["docs/review.md".to_string()]));
    app.hold.insert("send_prompt");
    let aborted = app.order_with("o2", |o| o.scope = scope());
    app.settle();
    app.send(InputKind::Abort(aborted.clone()));
    app.settle();
    assert_eq!(kept_reports(&app, &aborted), Some(Vec::new()));
}

#[test]
fn a_done_order_stays_in_the_panel_until_it_is_deleted_and_an_aborted_one_does_not() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    app.send(InputKind::Delete(id.clone()));
    assert!(
        app.refusals
            .iter()
            .any(|r| r.order.as_ref() == Some(&id) && r.why == Refused::NotNow),
        "an open order is not deleted"
    );
    assert!(app.factory.order(&id).is_some());
    app.accept(&id);
    app.settle();
    app.hold.insert("send_prompt");
    let aborted = app.order("o2");
    app.settle();
    app.send(InputKind::Abort(aborted));
    app.settle();
    let panel = Panel::new(&app.factory, app.at());
    let listed: Vec<(Station, Vec<OrderId>)> = panel
        .groups()
        .iter()
        .map(|(station, rows)| (*station, rows.iter().map(|r| r.id().clone()).collect()))
        .collect();
    assert_eq!(listed, [(Station::Done, vec![id.clone()])]);
    assert!(!panel.dot(), "a done order does not wait for the user");
    app.send(InputKind::Delete(id.clone()));
    assert!(app.factory.order(&id).is_none());
    assert!(
        app.effects
            .iter()
            .any(|e| matches!(e, Effect::App(AppEffect::DeleteOrder { order }) if *order == id))
    );
    assert!(Panel::new(&app.factory, app.at()).groups().is_empty());
}

fn fault(words: &str) -> Fault {
    Fault::new(FaultKind::Permanent, "", words)
}

#[test]
fn a_failed_cleanup_leaves_an_aborted_order_aborted_and_is_tried_again_on_continue() {
    for effect in ["remove_checkpoints", "remove_worktree"] {
        let mut app = app();
        let id = app.order("o1");
        app.settle();
        app.hold.insert(effect);
        app.send(InputKind::Abort(id.clone()));
        app.settle();
        let Some(Effect::Operation(
            OperationEffect::RemoveCheckpoints { op, .. } | OperationEffect::RemoveWorktree { op, .. },
        )) = app.take(effect)
        else {
            panic!("the cleanup asks for {effect}")
        };
        app.send(InputKind::Done {
            order: id.clone(),
            op,
            result: OpResult::Failed {
                fault: fault("cannot lock ref"),
            },
        });
        assert_eq!(app.condition(&id), Condition::Aborted, "{effect}");
        assert_eq!(app.get(&id).work().cleanup_fault(), Some(&fault("cannot lock ref")));
        app.assert_replays();
        app.hold.clear();
        let prompts = app.asked("send_prompt");
        let removals = app.asked(effect);
        app.send(InputKind::Continue(id.clone()));
        app.settle();
        assert_eq!(app.asked(effect), removals + 1, "{effect} is tried again");
        assert_eq!(app.asked("send_prompt"), prompts, "no agent works again");
        assert_eq!(app.condition(&id), Condition::Aborted);
        assert!(!app.get(&id).work().left_behind());
        app.assert_replays();
    }
}

#[test]
fn an_order_aborted_during_its_preparation_removes_what_the_preparation_made() {
    let mut app = app();
    app.hold.insert("prepare_worktree");
    let id = app.order("o1");
    app.settle();
    let Some(Effect::Operation(OperationEffect::PrepareWorktree { op, .. })) = app.take("prepare_worktree") else {
        panic!("the worktree is asked for")
    };
    app.send(InputKind::Abort(id.clone()));
    app.settle();
    assert_eq!(app.asked("remove_worktree"), 0, "the preparation still runs");
    app.send(InputKind::Verified {
        order: id.clone(),
        op,
        reached: None,
    });
    app.settle();
    assert_eq!(app.asked("remove_worktree"), 1);
    assert!(!app.get(&id).work().left_behind());
    app.assert_replays();
}

#[test]
fn a_worktree_finished_after_the_abort_is_removed() {
    let mut app = app();
    app.hold.insert("prepare_worktree");
    let id = app.order("o1");
    app.settle();
    let prepared = app.take("prepare_worktree").expect("the worktree is asked for");
    app.send(InputKind::Abort(id.clone()));
    app.settle();
    let done = app.reply(&prepared).expect("the preparation's result");
    app.send(done);
    app.settle();
    assert_eq!(app.asked("remove_worktree"), 1);
    assert_eq!(app.get(&id).work().worktree(), None);
    app.assert_replays();
}

#[test]
fn a_failed_partial_acceptance_drops_the_choice_to_keep_the_branch() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    app.hold.insert("reject_hunks");
    app.send(InputKind::KeepBranch {
        order: id.clone(),
        fingerprint: app.fingerprint(&id),
        rejected: vec![ide_factory::HunkId("src/lib.rs#2".into())],
    });
    app.settle();
    let Some(Effect::Operation(OperationEffect::RejectHunks { op, .. })) = app.take("reject_hunks") else {
        panic!("the hunks are reversed")
    };
    app.send(InputKind::Done {
        order: id.clone(),
        op,
        result: OpResult::Failed {
            fault: fault("index.lock"),
        },
    });
    app.hold.clear();
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    app.send(InputKind::Accept {
        order: id.clone(),
        fingerprint: app.fingerprint(&id),
        rejected: Vec::new(),
    });
    app.settle();
    assert_eq!(app.station(&id), Station::Done);
    assert_eq!(app.asked("take_over"), 1, "a plain acceptance takes the work over");
    app.assert_replays();
}
