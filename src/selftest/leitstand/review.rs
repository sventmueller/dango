//! The `leitstand-review` scenario (E224, C55): the builder changes two files; at acceptance the order's tab shows
//! both in its review, the user drops the hunk of one, opens the other as an excerpt (E368), looks through both files
//! and presses "Abnehmen". The dropped change goes, the new state is checked again, and the acceptance closes for it:
//! the base branch gets the kept file only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_factory::options::NewOrder;
use ide_factory::routing::{Agent, AgentStatus};
use ide_factory::{Condition, OrderId, WaitReason};
use ide_session::{End, Script, ScriptTurn, Step};
use ide_ui_factory::model::detail::Command as OrderCommand;

use super::super::helpers::{wait_within, window_of};
use super::super::{check, finish, give_up, give_up_saying, snapshot};
use crate::leitstand::Command;

const SCENARIO: &str = "leitstand-review";
const PROJECT: &str = "leitstand-review-project";
const WORKFLOW: &str = "[[gates.command]]\nname = \"check\"\nrun = \"true\"\n";
const KEPT: &str = "kept.txt";
const DROPPED: &str = "dropped.txt";
/// How long a run of stations may take: git, the gate's sandbox and the disk lane, under the load of parallel runs.
const STATIONS: Duration = Duration::from_secs(120);
const SHORT: Duration = Duration::from_secs(20);

pub(crate) fn run() {
    let cx = crate::context::app();
    ide_leitstand::probe::use_script(
        cx.leitstand(),
        Some(Script::new(vec![ScriptTurn::new(
            vec![
                Step::Say("I confirm the criteria.".into()),
                Step::Write {
                    path: KEPT.into(),
                    contents: "kept\n".into(),
                },
                Step::Write {
                    path: DROPPED.into(),
                    contents: "dropped\n".into(),
                },
                Step::Say("Done.".into()),
            ],
            End::Succeed,
        )])),
    );
    ide_leitstand::probe::use_agents(
        cx.leitstand(),
        Some(BTreeMap::from([(Agent::Claude, AgentStatus::ready(&Agent::Claude))])),
    );
    let files = [("README.md", "# Review\n"), (".dango/factory.toml", WORKFLOW)];
    super::folder::ready(SCENARIO, PROJECT, &files, start);
}

/// Whether `id` of `root` waits for acceptance, with the fingerprint of its test report.
fn waiting(root: &Path, id: &OrderId) -> Option<String> {
    crate::context::app()
        .leitstand()
        .with_order(root, id, |o| {
            (*o.condition() == Condition::Waiting(WaitReason::Acceptance)).then(|| {
                o.review()
                    .evidence()
                    .map(|e| e.fingerprint().to_string())
                    .unwrap_or_default()
            })
        })
        .flatten()
}

fn review(root: &Path, id: &OrderId) -> Vec<ide_ui_git::review::ProbeFile> {
    window_of(root)
        .and_then(|c| ide_ui_factory::probe::review(c.handle(), c.context().factory_ui(), id))
        .unwrap_or_default()
}

fn start(root: PathBuf) {
    let cx = crate::context::app();
    let order = NewOrder {
        title: "Zwei Dateien".into(),
        goal: "Write kept.txt and dropped.txt.".into(),
        criteria: "- kept.txt holds kept\n".into(),
        ..NewOrder::default()
    };
    let Some(id) = cx.leitstand().command(&*cx, &root, Command::New(order)) else {
        return give_up(SCENARIO, "the order comes in");
    };
    let probe = (root.clone(), id.clone());
    wait_within(
        STATIONS,
        move || waiting(&probe.0, &probe.1).is_some(),
        move |ready| {
            let Some(controller) = window_of(&root).filter(|_| ready) else {
                return give_up_saying(SCENARIO, "the order waits for acceptance", format!("{id:?}"));
            };
            if !ide_ui_factory::open_order(controller.handle(), controller.context().factory_ui(), &id) {
                return give_up(SCENARIO, "the order's tab opens");
            }
            let probe = (root.clone(), id.clone());
            wait_within(
                SHORT,
                move || review(&probe.0, &probe.1).len() == 2,
                move |both| drop_one(root, id, both),
            );
        },
    );
}

/// Drops the hunk of one file and accepts the rest from the tab.
fn drop_one(root: PathBuf, id: OrderId, both: bool) {
    let files = review(&root, &id);
    check(
        "at acceptance the review lists both changed files, each hunk kept until the user drops it",
        both && files
            .iter()
            .all(|f| f.hunks.iter().all(ide_ui_git::review::ReviewHunk::accepted)),
        format!("{files:?}"),
    );
    let Some(hunk) = files
        .iter()
        .find(|f| f.path.ends_with(DROPPED))
        .and_then(|f| f.hunks.first())
        .map(|h| h.id().to_string())
    else {
        return give_up(SCENARIO, "the review shows the hunk to drop");
    };
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window stays open");
    };
    let (window, state) = (controller.handle(), controller.context().factory_ui());
    let dropped = ide_ui_factory::probe::toggle_hunk(window, state, &id, &hunk);
    let after = review(&root, &id);
    check(
        "unchecking a hunk's \"Annehmen\" marks it to be dropped",
        dropped
            && after
                .iter()
                .flat_map(|f| &f.hunks)
                .any(|h| h.id() == hunk && !h.accepted()),
        format!("{after:?}"),
    );
    looked_through(&root, &id, &hunk);
    if let Some(window) = controller.window() {
        window.displayIfNeeded();
        snapshot(&window, "leitstand-review");
    }
    if !ide_ui_factory::probe::press_order(window, state, &id, OrderCommand::Accept) {
        return give_up(SCENARIO, "\"Abnehmen\" can be pressed");
    }
    let probe = root.clone();
    wait_within(
        SHORT,
        move || sheet(&probe).is_some(),
        move |shown| {
            let Some((window, alert)) = sheet(&root).filter(|_| shown) else {
                return give_up(SCENARIO, "\"Abnehmen\" with a dropped hunk asks first");
            };
            window.endSheet_returnCode(&alert, objc2_app_kit::NSAlertFirstButtonReturn);
            let probe = (root.clone(), id.clone());
            wait_within(
                STATIONS,
                move || done(&probe.0, &probe.1),
                move |taken| checked_again(&root, taken),
            );
        },
    );
}

/// The kept file's hunk opens as an editable excerpt and closes again unchanged, the dropped hunk is kept and dropped
/// again, and both files are marked as looked through.
fn looked_through(root: &Path, id: &OrderId, dropped: &str) {
    let Some(controller) = window_of(root) else {
        return;
    };
    let (window, state) = (controller.handle(), controller.context().factory_ui());
    let files = review(root, id);
    let kept = files
        .iter()
        .find(|f| f.path.ends_with(KEPT))
        .and_then(|f| f.hunks.first())
        .map(|h| h.id().to_string())
        .unwrap_or_default();
    let opened = ide_ui_factory::probe::open_excerpt(window, state, id, &kept);
    let closed = ide_ui_factory::probe::close_excerpt(window, state, id, &kept);
    check(
        "a hunk of the review opens as an editable excerpt of the order's worktree and closes again unchanged",
        opened && closed,
        format!("opened {opened}, closed {closed}"),
    );
    let toggled = ide_ui_factory::probe::toggle_hunk(window, state, id, dropped)
        && ide_ui_factory::probe::toggle_hunk(window, state, id, dropped);
    let viewed = files
        .iter()
        .all(|f| ide_ui_factory::probe::view_file(window, state, id, &f.path));
    let after = review(root, id);
    check(
        "a dropped hunk is kept and dropped again by its checkbox, and each file is marked as looked through",
        toggled
            && viewed
            && after.iter().all(|f| f.viewed)
            && after
                .iter()
                .flat_map(|f| &f.hunks)
                .any(|h| h.id() == dropped && !h.accepted()),
        format!("{after:?}"),
    );
}

/// Whether `id` of `root` is taken over.
fn done(root: &Path, id: &OrderId) -> bool {
    crate::context::app()
        .leitstand()
        .with_order(root, id, |o| o.station() == ide_factory::Station::Done)
        .unwrap_or(false)
}

/// The new state without the dropped change was checked again and taken over: the base has only the kept file.
fn checked_again(root: &Path, taken: bool) {
    let kept = root.join(KEPT).is_file();
    let gone = !root.join(DROPPED).exists();
    check(
        "accepting with a dropped hunk makes a new state without it, which is checked again and taken over with only \
         the kept file",
        taken && kept && gone,
        format!("taken {taken}, kept {kept}, gone {gone}"),
    );
    finish(SCENARIO);
}

/// The sheet over the folder's window, with the window.
fn sheet(
    root: &Path,
) -> Option<(
    objc2::rc::Retained<objc2_app_kit::NSWindow>,
    objc2::rc::Retained<objc2_app_kit::NSWindow>,
)> {
    let window = window_of(root)?.window()?;
    let sheet = window.attachedSheet()?;
    Some((window, sheet))
}
