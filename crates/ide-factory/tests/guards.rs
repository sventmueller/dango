//! The guards that keep an order from passing G2, its gate set or the take-over queue by a side way (E164, E190,
//! E174): a partial acceptance closes only for the state it was given for, setup waits for the confirmed
//! gate set, an order made without a window waits for one, a late result moves nothing the user moved, and the queue
//! goes on whichever way its head leaves.

mod support;

use ide_factory::effect::Effect;
use ide_factory::effect::{CheckEffect, OperationEffect};
use ide_factory::event::{OpResult, Phase};
use ide_factory::ids::{BranchName, CommitHash, TreeHash};
use ide_factory::station::FailReason;
use ide_factory::{Condition, InputKind, PauseReason, Stage, Station, TakeOverBlocker, WaitReason};
use support::{App, WORKFLOW, rules};

fn app() -> App {
    App::new(Stage::One, rules(WORKFLOW))
}

/// An order whose G2 rejected a section, held in the review of what is left at its gate.
fn partially_accepted_in_review(app: &mut App) -> ide_factory::OrderId {
    let id = app.order("o1");
    app.settle();
    let fingerprint = app.fingerprint(&id);
    app.hold.insert("run_gate");
    app.send(InputKind::Accept {
        order: id.clone(),
        fingerprint,
        rejected: vec![ide_factory::HunkId("src/lib.rs#2".into())],
    });
    app.settle();
    assert_eq!(app.station(&id), Station::Review);
    assert!(app.get(&id).acceptance().partial());
    app.pending.clear();
    app.hold.clear();
    id
}

/// After new work of the builder the order waits for G2 again instead of being taken over.
fn asks_g2_again(app: &App, id: &ide_factory::OrderId) {
    assert_eq!(app.condition(id), Condition::Waiting(WaitReason::Acceptance));
    assert_eq!(app.get(id).acceptance().accepted(), None);
    assert!(!app.get(id).acceptance().partial());
    assert!(
        !app.effects
            .iter()
            .any(|e| matches!(e, Effect::Operation(OperationEffect::TakeOver { .. })))
    );
}

#[test]
fn back_to_the_builder_voids_a_partial_acceptance() {
    let mut app = app();
    let id = partially_accepted_in_review(&mut app);
    app.send(InputKind::BackToBuilder(id.clone(), "Also handle quotes.".into()));
    app.settle();
    asks_g2_again(&app, &id);
}

#[test]
fn changed_criteria_void_a_partial_acceptance() {
    let mut app = app();
    let id = partially_accepted_in_review(&mut app);
    app.send(InputKind::ChangeCriteria(
        id.clone(),
        "exports CSV\nquotes fields".into(),
    ));
    app.settle();
    asks_g2_again(&app, &id);
}

#[test]
fn work_by_hand_voids_a_partial_acceptance() {
    let mut app = app();
    let id = partially_accepted_in_review(&mut app);
    app.send(InputKind::ByHand(id.clone()));
    app.send(InputKind::BackToLeitstand(id.clone()));
    app.settle();
    asks_g2_again(&app, &id);
}

#[test]
fn an_edit_in_the_review_is_committed_and_reviewed_again_as_an_intervention() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    let commits = |app: &App| {
        app.effects
            .iter()
            .filter(|e| matches!(e, Effect::Operation(OperationEffect::Commit { .. })))
            .count()
    };
    let before = commits(&app);
    app.send(InputKind::Edited(id.clone()));
    app.settle();
    asks_g2_again(&app, &id);
    assert_eq!(commits(&app), before + 1, "the edit is committed as a state of its own");
    assert_eq!(app.get(&id).crew().interventions(), 1);
}

#[test]
fn an_edit_is_refused_while_the_order_does_not_wait_for_acceptance() {
    let mut app = app();
    app.hold.insert("run_gate");
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.station(&id), Station::Review);
    let before = app.effects.len();
    app.send(InputKind::Edited(id.clone()));
    assert_eq!(app.get(&id).crew().interventions(), 0);
    assert!(
        !app.effects[before..]
            .iter()
            .any(|e| matches!(e, Effect::Operation(OperationEffect::Commit { .. })))
    );
}

#[test]
fn a_rule_change_while_hunks_are_reversed_voids_the_partial_acceptance() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    let fingerprint = app.fingerprint(&id);
    app.hold.insert("reject_hunks");
    app.send(InputKind::Accept {
        order: id.clone(),
        fingerprint,
        rejected: vec![ide_factory::HunkId("src/lib.rs#2".into())],
    });
    app.settle();
    let stricter = rules(&format!("{WORKFLOW}[limits]\nturns_per_station = 10\n"));
    app.send(InputKind::Rules(Box::new(stricter)));
    app.hold.clear();
    app.settle();
    asks_g2_again(&app, &id);
}

#[test]
fn a_rule_change_voids_an_acceptance_kept_over_a_moved_base() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    app.merges.push_back(OpResult::Merged {
        head: CommitHash::new("m1"),
        tree: TreeHash::new("tm1"),
        base: CommitHash::new("base1"),
        moved: true,
    });
    app.takeovers.push_back(OpResult::Blocked {
        blocker: TakeOverBlocker::Dirty,
    });
    app.identical = true;
    app.hold.insert("take_over");
    app.accept(&id);
    app.settle();
    assert!(app.get(&id).acceptance().kept() && matches!(app.get(&id).phase(), Phase::TakingOver { .. }));
    let take_over = app.take("take_over").expect("the take-over runs");
    let stricter = rules(&format!("{WORKFLOW}[limits]\nturns_per_station = 10\n"));
    app.send(InputKind::Rules(Box::new(stricter)));
    let blocked = app.reply(&take_over).expect("it ends");
    app.send(blocked);
    app.hold.clear();
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    assert!(!app.get(&id).acceptance().kept());
    assert_eq!(app.get(&id).acceptance().accepted(), None);
}

#[test]
fn setup_waits_for_the_confirmed_gate_set() {
    let text = format!("[worktree]\nsetup = \"make setup\"\n{WORKFLOW}");
    let workflow = ide_factory::workflow::parse(&text).unwrap().workflow;
    let unconfirmed = ide_factory::workflow::rules::Rules::new(
        &ide_factory::workflow::UserDefaults::default(),
        Some(&workflow),
        &ide_factory::workflow::rules::Confirmations::default(),
    );
    let hash = unconfirmed.gate_hash().unwrap().clone();
    let mut app = App::new(Stage::One, unconfirmed);
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::GateCommandsChanged));
    assert_eq!(app.asked("prepare_worktree"), 0);
    app.send(InputKind::ConfirmGates(hash));
    app.settle();
    assert_eq!(app.station(&id), Station::Acceptance);
    assert!(app.effects.iter().any(|e| matches!(
        e,
        Effect::Operation(OperationEffect::PrepareWorktree { setup: Some(_), .. })
    )));
}

#[test]
fn a_test_service_that_does_not_start_stops_the_order_without_a_review_round() {
    let mut app = app();
    app.gates.push_back(ide_factory::gates::CommandOutcome {
        services_failed: true,
        excerpt: "Docker is not running".into(),
        ..Default::default()
    });
    let id = app.order("o1");
    app.settle();
    assert!(
        matches!(app.condition(&id), Condition::Failed(FailReason::Effect { fault, .. }) if fault.detail().contains("Docker"))
    );
    assert_eq!(app.get(&id).review().rounds(), 0);
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.station(&id), Station::Acceptance, "the check runs again");
    assert!(!app.get(&id).review().gates().is_empty());
}

#[test]
fn an_order_made_without_a_window_starts_only_once_one_opens() {
    let mut app = app();
    app.send(InputKind::Windows(false));
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.condition(&id), Condition::Paused(PauseReason::NoWindow));
    assert_eq!(app.asked("prepare_worktree") + app.asked("start_session"), 0);
    app.send(InputKind::Windows(true));
    app.settle();
    assert_eq!(app.station(&id), Station::Acceptance);
}

/// Two orders accepted into `main`, the first's take-over held and the second queued behind it.
fn queued_behind_the_first(app: &mut App) -> (ide_factory::OrderId, ide_factory::OrderId) {
    let first = app.order("o1");
    app.settle();
    let second = app.order("o2");
    app.settle();
    app.accept(&first);
    app.settle();
    app.accept(&second);
    app.settle();
    assert_eq!(app.get(&second).phase(), Phase::Queue);
    (first, second)
}

#[test]
fn an_aborted_head_lets_the_take_over_queue_go_on() {
    let mut app = app();
    app.hold.insert("take_over");
    let (first, second) = queued_behind_the_first(&mut app);
    app.take("take_over").expect("the first's take-over");
    app.send(InputKind::Abort(first.clone()));
    app.hold.clear();
    app.settle();
    assert_eq!(app.condition(&first), Condition::Aborted);
    assert_eq!(app.station(&second), Station::Done);
}

#[test]
fn a_head_sent_back_to_the_review_lets_the_take_over_queue_go_on() {
    let mut app = app();
    app.merges.push_back(OpResult::Merged {
        head: CommitHash::new("m1"),
        tree: TreeHash::new("tm1"),
        base: CommitHash::new("base1"),
        moved: true,
    });
    app.identical = false;
    app.hold.insert("compare_diffs");
    let (first, second) = queued_behind_the_first(&mut app);
    app.hold.clear();
    app.settle();
    assert_eq!(app.condition(&first), Condition::Waiting(WaitReason::Acceptance));
    assert_eq!(app.station(&second), Station::Done);
}

#[test]
fn a_blocked_head_lets_the_take_over_queue_go_on() {
    let mut app = app();
    app.takeovers.push_back(OpResult::Blocked {
        blocker: TakeOverBlocker::OtherBranch(Some(BranchName::new("feature"))),
    });
    app.hold.insert("take_over");
    let (first, second) = queued_behind_the_first(&mut app);
    app.hold.clear();
    app.settle();
    assert!(matches!(
        app.condition(&first),
        Condition::Waiting(WaitReason::TakeOverBlocked { .. })
    ));
    assert_eq!(app.station(&second), Station::Done);
    app.send(InputKind::Continue(first.clone()));
    app.settle();
    assert_eq!(app.station(&first), Station::Done);
}

#[test]
fn a_late_commit_does_not_move_an_order_the_user_sent_back_to_the_builder() {
    let mut app = app();
    app.hold.insert("commit");
    let id = app.order("o1");
    app.settle();
    let commit = app.take("commit").expect("the commit after the turn");
    app.hold.insert("send_prompt");
    app.send(InputKind::BackToBuilder(id.clone(), "Rename the function.".into()));
    app.settle();
    assert!(matches!(app.get(&id).phase(), Phase::Turn { .. }));
    let reply = app.reply(&commit).expect("the commit's result");
    app.send(reply);
    app.settle();
    assert_eq!(app.station(&id), Station::Build);
    assert!(
        matches!(app.get(&id).phase(), Phase::Turn { .. }),
        "the builder's new turn goes on"
    );
    assert_eq!(
        app.get(&id).work().head().map(|(c, _)| c),
        Some(&CommitHash::new("c1")),
        "the commit is recorded"
    );
    assert_eq!(app.asked("diff_names") + app.asked("run_gate"), 0);
}

#[test]
fn a_gate_set_changed_during_the_review_reruns_what_changed_and_the_evidence_binds_only_that() {
    let gates = "[[gates.command]]\nname = \"check\"\nrun = \"make check\"\n\
                 [[gates.command]]\nname = \"lint\"\nrun = \"make lint\"\n";
    let mut app = App::new(Stage::One, rules(gates));
    app.hold.insert("run_gate");
    let id = app.order("o1");
    app.settle();
    let check = app.take("run_gate").expect("the first gate");
    let reply = app.reply(&check).unwrap();
    app.send(reply);
    let lint = app.take("run_gate").expect("the second gate");
    app.send(InputKind::Rules(Box::new(rules(
        &gates.replace("make check", "make test"),
    ))));
    let reply = app.reply(&lint).unwrap();
    app.send(reply);
    app.hold.clear();
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    let runs: Vec<String> = app
        .effects
        .iter()
        .filter_map(|e| match e {
            Effect::Check(CheckEffect::RunGate { run, .. }) => Some(run.command.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(runs, ["make check", "make lint", "make test"]);
    let bound: Vec<Option<&str>> = app
        .get(&id)
        .review()
        .evidence()
        .expect("sealed")
        .gates()
        .iter()
        .filter(|g| g.command.is_some())
        .map(|g| g.run.as_deref())
        .collect();
    assert_eq!(bound, [Some("make lint"), Some("make test")]);
}
