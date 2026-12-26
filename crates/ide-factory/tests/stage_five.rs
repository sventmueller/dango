//! Phase 17 stage 5: the planner's questions before the specification (E221) and the split of a large order into
//! sub-orders that start once their predecessors are taken over, share the parent's budget and stop only their
//! successors (E222).

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

mod support;

use ide_factory::budget::{Budget, BudgetScope, UsageReport};
use ide_factory::effect::Effect;
use ide_factory::effect::{OperationEffect, SessionEffect};
use ide_factory::event::{OpResult, Phase};
use ide_factory::fault::Fault;
use ide_factory::ids::CommitHash;
use ide_factory::options::OptionChange;
use ide_factory::panel::Hold;
use ide_factory::relevance::{Change, ChangeKind};
use ide_factory::split::{SplitEdit, SplitProblem};
use ide_factory::{
    Condition, Families, InputKind, OrderId, PauseReason, PredecessorStop, Refused, Stage, Station, WaitReason,
};
use support::{App, WORKFLOW, rules};

/// Parser and Docs build on nothing, Export on Parser.
const SPLIT: &str = r#"{"split":[
  {"title":"Parser","goal":"Read the format.","criteria":["parses the header"],"paths":["src/a/**"]},
  {"title":"Docs","criteria":["documents the format"],"paths":["src/b/**"]},
  {"title":"Export","criteria":["exports the format"],"paths":["src/c/**"],"after":[1]}
]}"#;

fn app() -> App {
    App::new(Stage::Three, rules(WORKFLOW))
}

fn child(n: usize) -> OrderId {
    OrderId(format!("o1-{n}"))
}

/// An app whose planner splits order `o1` as [`SPLIT`] says, the split waiting for G1; each part's diff stays in its
/// paths.
fn split_waiting() -> (App, OrderId) {
    let mut app = app();
    app.plans.push_back(SPLIT.into());
    for (n, path) in [(1, "src/a/x.rs"), (2, "src/b/x.rs"), (3, "src/c/x.rs")] {
        app.order_diffs
            .insert(child(n), vec![Change::new(path, ChangeKind::Modified)]);
    }
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::SplitApproval));
    assert_eq!(app.get(&id).family().proposed_split().map(<[_]>::len), Some(3));
    (app, id)
}

fn prompts(app: &App, order: &OrderId) -> Vec<String> {
    app.effects
        .iter()
        .filter_map(|e| match e {
            Effect::Session(SessionEffect::SendPrompt { order: o, text, .. }) if o == order => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn prepared_at(app: &App, order: &OrderId) -> Option<CommitHash> {
    app.effects.iter().find_map(|e| match e {
        Effect::Operation(OperationEffect::PrepareWorktree { order: o, base, .. }) if o == order => Some(base.clone()),
        _ => None,
    })
}

fn take_for(app: &mut App, name: &str, order: &OrderId) -> Effect {
    let at = app
        .pending
        .iter()
        .position(|e| support::kind(e) == name && e.order() == Some(order))
        .unwrap_or_else(|| panic!("a pending {name} of {order}"));
    app.pending.remove(at).unwrap()
}

#[test]
fn the_planner_asks_first_and_writes_the_spec_with_the_answers() {
    let mut app = App::new(Stage::Two, rules(WORKFLOW));
    app.plans
        .push_back(r#"{"questions":["Which delimiter?","With a header?"]}"#.into());
    let id = app.order("o1");
    app.settle();
    let questions = vec!["Which delimiter?".to_string(), "With a header?".to_string()];
    assert_eq!(
        app.condition(&id),
        Condition::Waiting(WaitReason::Clarification {
            questions: questions.clone()
        })
    );
    assert_eq!(app.get(&id).family().open_questions(), Some(questions.as_slice()));
    assert!(app.get(&id).review().spec().is_none());
    assert!(
        prompts(&app, &id)[0].contains(r#""questions""#),
        "the first prompt offers questions"
    );
    app.send(InputKind::AnswerQuestions {
        order: id.clone(),
        answers: vec!["Semicolon".into(), "Yes".into()],
    });
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::SpecApproval));
    let second = &prompts(&app, &id)[1];
    assert!(
        second.contains("Q: Which delimiter?") && second.contains("A: Semicolon"),
        "{second}"
    );
    assert_eq!(
        app.get(&id).family().clarifications()[0].answers.as_deref(),
        Some(["Semicolon".to_string(), "Yes".to_string()].as_slice())
    );
    app.assert_replays();
}

#[test]
fn questions_end_after_two_rounds() {
    let mut app = App::new(Stage::Two, rules(WORKFLOW));
    for _ in 0..3 {
        app.plans.push_back(r#"{"questions":["Why?"]}"#.into());
    }
    let id = app.order("o1");
    for _ in 0..2 {
        app.settle();
        assert!(matches!(
            app.condition(&id),
            Condition::Waiting(WaitReason::Clarification { .. })
        ));
        app.send(InputKind::Continue(id.clone()));
    }
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::SpecApproval));
    assert_eq!(app.get(&id).family().clarifications().len(), 2);
    let sent = prompts(&app, &id);
    assert_eq!(sent.len(), 4);
    assert!(
        sent[2].contains("not answered"),
        "a round let pass leaves the answers open"
    );
    assert!(
        !sent[2].contains(r#""questions""#),
        "the third prompt offers no questions"
    );
    assert!(sent[3].contains("Do not ask further questions"));
}

#[test]
fn independent_parts_build_side_by_side_and_a_dependent_one_on_the_new_base() {
    let (mut app, id) = split_waiting();
    app.send(InputKind::Approve(id.clone()));
    assert_eq!(app.station(&child(1)), Station::Build);
    assert_eq!(
        app.station(&child(2)),
        Station::Build,
        "the independent part runs beside the first"
    );
    assert_eq!(app.station(&child(3)), Station::Intake);
    assert_eq!(app.get(&child(3)).phase(), Phase::Predecessors);
    let ids: Vec<&OrderId> = Families::of(&app.factory)
        .children_of(&id)
        .iter()
        .map(|o| o.id())
        .collect();
    assert_eq!(ids, [&child(1), &child(2), &child(3)]);
    assert_eq!(
        Families::of(&app.factory).parent_of(&child(3)).map(|o| o.id()),
        Some(&id)
    );
    let before: Vec<&OrderId> = Families::of(&app.factory)
        .predecessors(&child(3))
        .iter()
        .map(|o| o.id())
        .collect();
    assert_eq!(before, [&child(1)]);
    app.settle();
    assert!(
        app.get(&id).work().worktree().is_none(),
        "the split order gives up its worktree"
    );
    assert_eq!(app.get(&id).phase(), Phase::Parts);
    for n in [1, 2] {
        assert_eq!(app.condition(&child(n)), Condition::Waiting(WaitReason::Acceptance));
    }
    assert_eq!(app.station(&child(3)), Station::Intake);
    assert_eq!(
        Hold::of(&app.factory, app.get(&child(3))),
        Some(Hold::Predecessors {
            titles: vec!["Parser".into()]
        })
    );
    assert_eq!(
        Families::of(&app.factory).next_acceptance(&id).map(|o| o.id()),
        Some(&child(1))
    );
    app.takeovers.push_back(OpResult::TakenOver {
        commit: CommitHash::new("landed-parser"),
    });
    app.accept(&child(1));
    app.settle();
    assert_eq!(app.station(&child(1)), Station::Done);
    assert_eq!(app.condition(&child(3)), Condition::Waiting(WaitReason::Acceptance));
    assert_eq!(
        prepared_at(&app, &child(3)),
        Some(CommitHash::new("landed-parser")),
        "the dependent part starts on the base its predecessor left"
    );
    let taken = app
        .effects
        .iter()
        .position(|e| matches!(e, Effect::Operation(OperationEffect::TakeOver { order, .. }) if *order == child(1)));
    let prepared = app.effects.iter().position(
        |e| matches!(e, Effect::Operation(OperationEffect::PrepareWorktree { order, .. }) if *order == child(3)),
    );
    assert!(taken < prepared);
    app.accept(&child(2));
    app.settle();
    app.accept(&child(3));
    app.settle();
    assert_eq!(app.station(&id), Station::Done);
    app.assert_replays();
}

#[test]
fn a_failed_part_holds_only_its_successor() {
    let (mut app, id) = split_waiting();
    app.send(InputKind::Approve(id.clone()));
    app.hold.insert("prepare_worktree");
    app.settle();
    let Effect::Operation(OperationEffect::PrepareWorktree { op, .. }) =
        take_for(&mut app, "prepare_worktree", &child(1))
    else {
        unreachable!("taken by its kind")
    };
    app.send(InputKind::Done {
        order: child(1),
        op,
        result: OpResult::Failed {
            fault: Fault::said("disk full"),
        },
    });
    assert!(matches!(app.condition(&child(1)), Condition::Failed(_)));
    assert_eq!(
        app.condition(&child(3)),
        Condition::Waiting(WaitReason::PredecessorStopped {
            order: child(1),
            stop: PredecessorStop::Failed
        })
    );
    app.hold.clear();
    app.settle();
    assert_eq!(
        app.condition(&child(2)),
        Condition::Waiting(WaitReason::Acceptance),
        "the independent part goes on"
    );
    assert!(matches!(
        app.condition(&child(3)),
        Condition::Waiting(WaitReason::PredecessorStopped { .. })
    ));
    app.send(InputKind::Continue(child(1)));
    assert_eq!(app.condition(&child(3)), Condition::Running);
    assert_eq!(app.get(&child(3)).phase(), Phase::Predecessors);
    app.settle();
    assert_eq!(app.condition(&child(1)), Condition::Waiting(WaitReason::Acceptance));
    app.assert_replays();
}

#[test]
fn an_aborted_part_lets_its_successor_go_on_only_on_the_user_s_word() {
    let (mut app, id) = split_waiting();
    app.send(InputKind::Approve(id.clone()));
    app.send(InputKind::Abort(child(1)));
    app.settle();
    assert_eq!(
        app.condition(&child(3)),
        Condition::Waiting(WaitReason::PredecessorStopped {
            order: child(1),
            stop: PredecessorStop::Aborted
        })
    );
    app.send(InputKind::Continue(child(3)));
    assert!(app.get(&child(3)).options().part().is_some_and(|p| p.after.is_empty()));
    app.settle();
    for n in [2, 3] {
        app.accept(&child(n));
        app.settle();
        assert_eq!(app.station(&child(n)), Station::Done);
    }
    assert_eq!(app.station(&id), Station::Done, "done once every part is finished");
    app.assert_replays();
}

#[test]
fn the_parts_share_the_parent_s_budget() {
    let mut app = app();
    app.plans.push_back(
        r#"{"split":[{"title":"A","criteria":["a"],"paths":["src/a/**"]},{"title":"B","criteria":["b"],"paths":["src/b/**"]}]}"#
            .into(),
    );
    app.order_diffs
        .insert(child(1), vec![Change::new("src/a/x.rs", ChangeKind::Modified)]);
    app.order_diffs
        .insert(child(2), vec![Change::new("src/b/x.rs", ChangeKind::Modified)]);
    app.usage = Some(UsageReport {
        dollars: Some(0.4),
        tokens: None,
        tokens_reliable: false,
    });
    let id = app.order_with("o1", |o| o.budget = Some(Budget::new(Some(1.0), None, None)));
    app.settle();
    app.send(InputKind::Approve(id.clone()));
    app.settle();
    let paused: Vec<OrderId> = [child(1), child(2)]
        .into_iter()
        .filter(|c| {
            app.condition(c)
                == Condition::Paused(PauseReason::Budget {
                    scope: BudgetScope::Order,
                })
        })
        .collect();
    assert_eq!(paused.len(), 2, "the planner and both builders spent 1.2 of 1.0");
    assert!(
        paused.iter().all(|c| app.get(c).accounts().spend().dollars() < 1.0),
        "each one's own spending is under the budget"
    );
    assert!(Families::of(&app.factory).family_spend(&id).dollars() >= 1.0);
    app.send(InputKind::ChangeOption(
        paused[0].clone(),
        OptionChange::Budget(Some(Budget::new(Some(5.0), None, None))),
    ));
    assert!(
        matches!(app.refusals.last().map(|r| &r.why), Some(Refused::NotNow)),
        "a part's budget is its parent's"
    );
    app.send(InputKind::ChangeOption(
        id.clone(),
        OptionChange::Budget(Some(Budget::new(Some(5.0), None, None))),
    ));
    app.settle();
    for n in [1, 2] {
        assert_eq!(app.condition(&child(n)), Condition::Waiting(WaitReason::Acceptance));
    }
}

#[test]
fn invalid_splits_are_refused_with_a_reason() {
    let mut app = app();
    app.plans.push_back(
        r#"{"split":[{"title":"A","criteria":["a"],"after":[2]},{"title":"B","criteria":["b"],"after":[1]}]}"#.into(),
    );
    app.plans.push_back(SPLIT.into());
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::SplitApproval));
    assert!(app.logs[&id].contains("split_refused"));
    assert!(prompts(&app, &id)[1].contains("in a circle"), "the planner learns why");
    let refused = |app: &mut App, edits: Vec<SplitEdit>| {
        app.send(InputKind::ApproveSplit {
            order: id.clone(),
            edits,
        });
        match app.refusals.last().map(|r| r.why.clone()) {
            Some(Refused::Split { problem }) => problem,
            other => panic!("refused as a split, not {other:?}"),
        }
    };
    assert_eq!(
        refused(&mut app, vec![SplitEdit::Merge { into: 1, from: 1 }]),
        SplitProblem::MergeWithItself { part: 1 }
    );
    assert_eq!(
        refused(&mut app, vec![SplitEdit::Strike { part: 7 }]),
        SplitProblem::UnknownPart { part: 7 }
    );
    let all = (0..3).map(|part| SplitEdit::Strike { part }).collect();
    assert_eq!(refused(&mut app, all), SplitProblem::TooFew { count: 0 });
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::SplitApproval));
    assert!(app.get(&id).family().children().is_empty());
}

#[test]
fn g1_edits_reach_the_parts_and_their_builders() {
    let (mut app, id) = split_waiting();
    app.send(InputKind::ApproveSplit {
        order: id.clone(),
        edits: vec![
            SplitEdit::Strike { part: 2 },
            SplitEdit::Comment {
                part: 1,
                text: "Write it in English.".into(),
            },
        ],
    });
    app.settle();
    assert_eq!(app.get(&id).family().children(), [child(1), child(2)]);
    assert!(app.factory.order(&child(3)).is_none());
    let build = &prompts(&app, &child(2))[0];
    assert!(build.contains("Write it in English."), "{build}");
    assert!(
        build.contains("Export the table as CSV."),
        "the parent's goal as context"
    );
    assert!(build.contains("sub-order 2"), "{build}");
}

#[test]
fn a_split_order_comes_back_after_a_restart() {
    let (mut app, id) = split_waiting();
    app.hold.insert("run_gate");
    app.send(InputKind::Approve(id.clone()));
    app.settle();
    app.send(InputKind::Quit);
    let mut next = app.restart_with(rules(WORKFLOW));
    next.order_diffs = app.order_diffs.clone();
    next.assert_replays();
    assert_eq!(next.get(&id).family().children().len(), 3);
    next.send(InputKind::Resume(None));
    for _ in 0..6 {
        next.settle();
        let waiting: Vec<OrderId> = Families::of(&next.factory)
            .children_of(&id)
            .iter()
            .filter(|c| *c.condition() == Condition::Waiting(WaitReason::Acceptance))
            .map(|c| c.id().clone())
            .collect();
        for order in waiting {
            next.accept(&order);
        }
    }
    next.settle();
    assert_eq!(next.station(&id), Station::Done);
    next.assert_replays();
}
