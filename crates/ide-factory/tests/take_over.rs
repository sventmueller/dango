//! The take-over against what changes meanwhile: a target branch that conflicts goes back to the builder
//! and becomes the base of the review after it, and rules that change while the work goes into the target ask for
//! nothing again.

mod support;

use ide_factory::effect::{CheckEffect, Effect};
use ide_factory::event::OpResult;
use ide_factory::ids::{CommitHash, TreeHash};
use ide_factory::{Condition, InputKind, Stage, Station, TakeOverBlocker, WaitReason};
use support::{App, WORKFLOW, rules};

const OTHER_RULES: &str = "[[gates.command]]\nname = \"check\"\nrun = \"make other\"\n";

fn app() -> App {
    App::new(Stage::One, rules(WORKFLOW))
}

fn conflict() -> OpResult {
    OpResult::Conflict {
        paths: vec!["src/lib.rs".into()],
    }
}

#[test]
fn after_a_conflict_the_review_diffs_against_the_target_that_was_merged_in() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    app.merges.push_back(OpResult::Conflict {
        paths: vec!["src/lib.rs".into()],
    });
    app.merges.push_back(OpResult::Merged {
        head: CommitHash::new("m1"),
        tree: TreeHash::new("tm1"),
        base: CommitHash::new("base1"),
        moved: true,
    });
    app.accept(&id);
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    let last = app.effects.iter().rev().find_map(|e| match e {
        Effect::Check(CheckEffect::DiffNames { base, .. }) => Some(base.clone()),
        _ => None,
    });
    assert_eq!(last, Some(CommitHash::new("base1")));
}

#[test]
fn a_builder_that_leaves_the_conflict_spends_the_review_rounds_and_then_asks_the_user() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    app.merges.extend((0..20).map(|_| conflict()));
    app.accept(&id);
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::ReviewRoundsSpent));
    app.merges.clear();
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
}

#[test]
fn rules_that_change_while_the_work_is_taken_over_do_not_ask_for_it_again() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    app.hold.insert("take_over");
    app.accept(&id);
    app.settle();
    let take_over = app.take("take_over").expect("the take-over runs");
    app.send(InputKind::Rules(Box::new(rules(OTHER_RULES))));
    let done = app.reply(&take_over).expect("it ends");
    app.send(done);
    app.hold.clear();
    app.settle();
    assert_eq!(app.station(&id), Station::Done);
}

#[test]
fn rules_that_changed_during_a_take_over_that_was_blocked_count_before_the_next_one() {
    let mut app = app();
    let id = app.order("o1");
    app.settle();
    let before = app.fingerprint(&id);
    app.takeovers.push_back(OpResult::Blocked {
        blocker: TakeOverBlocker::Dirty,
    });
    app.hold.insert("take_over");
    app.accept(&id);
    app.settle();
    let take_over = app.take("take_over").expect("the take-over runs");
    app.send(InputKind::Rules(Box::new(rules(OTHER_RULES))));
    let blocked = app.reply(&take_over).expect("it ends");
    app.send(blocked);
    app.hold.clear();
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    assert_ne!(app.fingerprint(&id), before);
}
