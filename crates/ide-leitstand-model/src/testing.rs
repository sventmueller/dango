//! Factories for the models' tests, driven as the app drives them.

use std::collections::VecDeque;

use ide_factory::effect::{CheckEffect, OperationEffect};
use ide_factory::event::{BaseRef, OpResult};
use ide_factory::fault::{Fault, FaultKind};
use ide_factory::ids::{BranchName, CommitHash, FrozenDir, TreeHash, WorktreePath};
use ide_factory::options::NewOrder;
use ide_factory::workflow::rules::Rules;
use ide_factory::{Effect, Factory, Input, InputKind, OrderId, Stage, Stamp};

/// The factory of [`waiting`] restored from its log, in which a newer build wrote the last entry.
pub(crate) fn continued_by_a_newer_build() -> Factory {
    let (_, mut log) = waiting_with_log();
    let mut last = log.last().expect("the order came in").clone();
    last.seq += 1;
    let newer = last.line().expect("an entry is JSON");
    let mut text: String = log
        .drain(..)
        .map(|entry| entry.line().expect("an entry is JSON"))
        .collect();
    text.push_str(&newer.replace("\"v\":1", "\"v\":2"));
    let at = Stamp::new(1, 1_700_000_100_000);
    Factory::restore(Stage::One, Rules::default(), &[text], at).factory
}

/// A factory whose one order, "CSV export", waits for the user, as nothing is ready to build it.
pub(crate) fn waiting() -> Factory {
    waiting_with_log().0
}

fn waiting_with_log() -> (Factory, Vec<ide_factory::log::LogEntry>) {
    let mut log = Vec::new();
    let mut factory = Factory::new(Stage::One, Rules::default());
    let mut wall = 1_700_000_000_000;
    let mut pending = VecDeque::from([InputKind::NewOrder {
        id: OrderId("o1".into()),
        order: NewOrder {
            title: "CSV export".into(),
            goal: "Export the table as CSV.".into(),
            criteria: "- exports CSV\n".into(),
            ..NewOrder::default()
        },
        base: BaseRef {
            branch: Some(BranchName::new("main")),
            commit: Some(CommitHash::new("c0")),
        },
        dirty: false,
    }]);
    while let Some(kind) = pending.pop_front() {
        wall += 1;
        let step = factory.handle(Input::new(Stamp::new(wall, wall), kind));
        log.extend(step.log);
        for effect in step.effects {
            match effect {
                Effect::Operation(OperationEffect::PrepareWorktree { order, op, .. }) => {
                    pending.push_back(InputKind::Done {
                        result: OpResult::Prepared {
                            path: WorktreePath::new(format!("/tmp/{order}")),
                            tree: TreeHash::new("tree-base"),
                            setup: None,
                            copied: Vec::new(),
                        },
                        order,
                        op,
                    })
                }
                Effect::Check(CheckEffect::FreezeConfig { order, .. }) => {
                    let frozen = FrozenDir::new(format!("/tmp/frozen-{order}"));
                    pending.push_back(InputKind::Frozen(order, Ok(frozen)));
                }
                _ => {}
            }
        }
    }
    (factory, log)
}

/// The factory of [`waiting`] whose order was aborted, and whose cleanup failed with `words`.
pub(crate) fn cleanup_failed(words: &str) -> Factory {
    let mut factory = waiting();
    let at = |ms: u64| Stamp::new(1_700_000_100_000 + ms, 1_700_000_100_000 + ms);
    let step = factory.handle(Input::new(at(0), InputKind::Abort(OrderId("o1".into()))));
    let failed = step.effects.into_iter().find_map(|effect| match effect {
        Effect::Operation(OperationEffect::RemoveCheckpoints { order, op, .. }) => Some(InputKind::Done {
            order,
            op,
            result: OpResult::Failed {
                fault: Fault::new(FaultKind::Permanent, "", words),
            },
        }),
        _ => None,
    });
    factory.handle(Input::new(at(1), failed.expect("the cleanup begins")));
    factory
}
