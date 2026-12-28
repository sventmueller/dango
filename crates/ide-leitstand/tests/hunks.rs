//! The hunks an order's tab offers for partial acceptance (C55): read before the builder changed anything they are
//! none, at acceptance they are those of its change all the same; and a rejection chosen from hunks shown before the
//! file changed by hand is refused instead of reversing another change.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

#[expect(dead_code, reason = "nothing in this test asks as a client does")]
mod app;

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use app::App;
use ide_factory::event::Phase;
use ide_factory::options::NewOrder;
use ide_factory::routing::Agent;
use ide_factory::{Condition, FailReason, HunkId, OrderId, Role, WaitReason};
use ide_leitstand::{Command, probe};
use ide_session::{End, Script, ScriptTurn, Step};

const FILE: &str = "README.md";
const BEFORE: &str = "# Hunks\n";
const BUILT: &str = "# Hunks\n\nChanged by the builder.\n";
const BY_HAND: &str = "# Hunks\n\nChanged by hand.\n";
/// A named pipe beside the repository: the builder's write into it holds the turn until the test reads from it.
const HOLD: &str = "hold";

fn main() {
    let app = App::start((FILE, BEFORE), &[Agent::Claude], |scratch| {
        let hold = scratch.join(HOLD);
        ide_core::testing::named_pipe(&hold);
        BTreeMap::from([((String::new(), Role::Builder), builder(&hold))])
    });
    let id = app.new_order(NewOrder {
        title: "Abschnitte prüfen".into(),
        goal: "Change README.md.".into(),
        criteria: "- README.md is changed\n".into(),
        ..NewOrder::default()
    });
    let released = opened_before_the_change(&app, &id);
    app.until("the order waits for acceptance", || {
        app.waits_for(&id, &WaitReason::Acceptance)
    });
    drop(released);
    let hunk = offered_at_acceptance(&app, &id);
    a_stale_rejection_is_refused(&app, &id, hunk);
    app.command(Command::Abort(id));
    app.quit();
}

fn builder(hold: &Path) -> Script {
    let write = |path: &Path, contents: &str| Step::Write {
        path: path.into(),
        contents: contents.into(),
    };
    let steps = vec![
        Step::Say("I confirm the criteria.".into()),
        write(hold, "held\n"),
        write(Path::new(FILE), BUILT),
        Step::Say("Done.".into()),
    ];
    Script::new(vec![ScriptTurn::new(steps, End::Succeed)])
}

/// The hunks the order's tab lists now, with their titles.
fn shown(app: &App, id: &OrderId) -> Vec<(HunkId, String)> {
    let detail = app.leitstand().detail(&app.root, id);
    detail
        .map(|detail| detail.sections().iter().map(|s| (s.id().clone(), s.title())).collect())
        .unwrap_or_default()
}

/// Opens the order's tab while the builder's turn runs, then lets the turn go on for as long as the result is kept.
fn opened_before_the_change(app: &App, id: &OrderId) -> File {
    app.until("the builder's turn runs", || {
        app.order(id, |o| matches!(o.phase(), Phase::Turn { .. })) == Some(true)
    });
    app.until("the tab's hunks are read", || {
        assert_eq!(shown(app, id), [], "nothing changed yet");
        probe::hunks_read(app.leitstand(), &app.root, id) == Some(0)
    });
    let runs = app.order(id, |o| matches!(o.phase(), Phase::Turn { .. }));
    assert_eq!(runs, Some(true), "the turn runs until the test lets it go on");
    let worktree = app.leitstand().worktree(&app.root, id).unwrap();
    assert_eq!(std::fs::read_to_string(worktree.join(FILE)).unwrap(), BEFORE);
    // Without the flag, opening would block this thread until the builder writes.
    let mut pipe = OpenOptions::new();
    pipe.read(true).custom_flags(libc::O_NONBLOCK);
    pipe.open(app.root.with_file_name(HOLD)).unwrap()
}

fn offered_at_acceptance(app: &App, id: &OrderId) -> HunkId {
    app.until("the tab offers a hunk", || !shown(app, id).is_empty());
    let hunks = shown(app, id);
    let [(hunk, title)] = &hunks[..] else {
        panic!("one hunk for the builder's change: {hunks:?}");
    };
    assert!(title.starts_with(FILE), "{title}");
    hunk.clone()
}

fn a_stale_rejection_is_refused(app: &App, id: &OrderId, hunk: HunkId) {
    let file = app.leitstand().worktree(&app.root, id).unwrap().join(FILE);
    std::fs::write(&file, BY_HAND).unwrap();
    app.accept(id, vec![hunk]);
    app.until("the order fails", || {
        app.order(id, |o| matches!(o.condition(), Condition::Failed(_))) == Some(true)
    });
    let refused = app.order(
        id,
        |o| matches!(o.condition(), Condition::Failed(FailReason::Effect { effect, .. }) if effect == "reject hunks"),
    );
    assert_eq!(refused, Some(true), "{}", app.states());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        BY_HAND,
        "the refused rejection reverses nothing"
    );
}
