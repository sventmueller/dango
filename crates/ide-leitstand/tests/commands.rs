//! What the user's commands leave: a refusal lasts until the next command and is said again when it comes again, and an
//! order aborted while its setup command runs leaves neither worktree nor branch.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

#[expect(dead_code, reason = "no order of this test reaches its acceptance")]
mod app;

use std::collections::BTreeMap;
use std::path::Path;

use app::App;
use ide_factory::event::Phase;
use ide_factory::options::NewOrder;
use ide_factory::routing::Agent;
use ide_factory::workflow::WORKFLOW_FILE;
use ide_factory::{Condition, OrderId};
use ide_git::thread_trees;
use ide_leitstand::Command;

const WORKFLOW: &str = "[[gates.command]]\nname = \"check\"\nrun = \"true\"\n\n[worktree]\nsetup = \"sleep 600\"\n";

fn main() {
    let app = App::start((WORKFLOW_FILE, WORKFLOW), &[Agent::Claude], |_| BTreeMap::new());
    let id = app.new_order(NewOrder {
        title: "Einrichtung".into(),
        goal: "Change README.md.".into(),
        criteria: "- README.md is changed\n".into(),
        ..NewOrder::default()
    });
    app.until("the setup command's worktree is there", || {
        app.order(&id, |o| matches!(o.phase(), Phase::Preparing { .. })) == Some(true) && worktree_of(&app, &id)
    });
    a_refusal_lasts_until_the_next_command(&app, &id);
    an_abort_removes_the_worktree_being_set_up(&app, &id);
    app.quit();
}

fn worktree_of(app: &App, id: &OrderId) -> bool {
    let trees = thread_trees::listed(&app.root).unwrap();
    trees.iter().any(|tree| tree.order.as_ref() == Some(&id.0))
}

fn has_branch(root: &Path, branch: &str) -> bool {
    root.join(".git/refs/heads").join(branch).exists()
}

fn a_refusal_lasts_until_the_next_command(app: &App, id: &OrderId) {
    let refused = |command: Command| {
        app.command(command);
        app.leitstand().refusals(&app.root)
    };
    let first = refused(Command::Approve(id.clone()));
    assert_eq!(first.len(), 1, "nothing waits for an approval");
    assert_eq!(
        refused(Command::Approve(id.clone())),
        first,
        "the same refusal is said again"
    );
    let taken = Command::DiffOpened(id.clone());
    assert_eq!(refused(taken), [], "a command that fits is not refused");
}

fn an_abort_removes_the_worktree_being_set_up(app: &App, id: &OrderId) {
    assert!(has_branch(&app.root, id.branch().as_str()));
    app.command(Command::Abort(id.clone()));
    app.until("the aborted order is cleaned up", || {
        app.order(id, |o| o.phase() == Phase::Idle && !o.work().left_behind()) == Some(true)
    });
    assert_eq!(app.order(id, |o| o.condition().clone()), Some(Condition::Aborted));
    assert!(!worktree_of(app, id));
    assert!(!has_branch(&app.root, id.branch().as_str()));
}
