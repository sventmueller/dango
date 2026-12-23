//! The `leitstand-server` scenario (E520): the way the shipped app takes, with the orders in the server app of the
//! self-test's own home. In a project without a workflow file a check command that passes on the base branch lets the
//! setup be confirmed, which writes `.dango/factory.toml` and lets the draft start (E227); its builder, a stand-in for
//! `claude` the server starts, asks a question, which shows in the order's tab; the answer from there reaches the
//! builder, and the order goes on until it is aborted.

use std::path::PathBuf;
use std::time::Duration;

use ide_factory::OrderId;
use ide_factory::workflow::WORKFLOW_FILE;
use ide_leitstand::Command;
use ide_ui_factory::model::words::Tone;
use ide_ui_factory::probe::{DraftControl, OrderSeen};
use splat_i18n::t;

use super::super::agent_stand_in::{StandIn, asking_turn};
use super::super::helpers::{self, wait_for_within, wait_within, window_of};
use super::super::{check, finish, give_up, give_up_saying, snapshot};
use super::order::the_order;
use super::trial::{self, TRIAL, press, project, typed};
use crate::leitstand::factory;

const SCENARIO: &str = "leitstand-server";
const PROJECT: &str = "leitstand-server-project";
const PASSES: &str = "test -f README.md";
const QUESTION: &str = "Should the notes use commas or semicolons?";
const ANSWER: &str = "Commas, please.";
/// How long the order may take to its builder's question: git, the sandbox and the stand-in's start under load.
const STATIONS: Duration = Duration::from_secs(120);

fn stand_in() -> StandIn {
    StandIn {
        dir: helpers::root(PROJECT).with_file_name("leitstand-server-claude"),
    }
}

pub(crate) fn run() {
    let (dir, root) = (stand_in().dir, helpers::root(PROJECT));
    if let Err(error) = StandIn::new(&dir, &root).and_then(|made| asking_turn(&made, &root, QUESTION)) {
        return give_up_saying(SCENARIO, "the stand-in for claude is written", error.to_string());
    }
    ide_ui_agent::probe::set_test_claude(stand_in().program());
    project(PROJECT, &[], |root| typed(root, PASSES, confirm));
}

/// The green trial allows confirming, which writes the workflow file and ends the setup.
fn confirm(root: PathBuf) {
    let cx = crate::context::app();
    check(
        "the folder's orders run in the server and not in the app",
        cx.leitstand_runtime().remote().served() && !cx.leitstand().has(&root),
        "",
    );
    let shown = trial::seen(&root).and_then(|s| s.setup);
    check(
        "a check command that passes on the base branch allows confirming the setup",
        shown.as_ref().is_some_and(|s| s.can_confirm && s.commands == [PASSES]),
        format!("{shown:?}"),
    );
    if let Some(window) = window_of(&root).and_then(|c| c.window()) {
        snapshot(&window, "leitstand-trial");
    }
    if !press(&root, DraftControl::ConfirmSetup) {
        return give_up(SCENARIO, "\"Einrichtung bestätigen\" can be pressed");
    }
    let probe = root.clone();
    wait_within(
        TRIAL,
        move || trial::seen(&probe).is_some_and(|s| s.setup.is_none() && s.start),
        move |done| {
            let file = std::fs::read_to_string(root.join(WORKFLOW_FILE)).unwrap_or_default();
            check(
                "confirming writes the workflow file with the command, ends the setup and lets the draft start",
                done && file.contains(PASSES),
                format!("{file:?} / {:?}", trial::seen(&root)),
            );
            start(root);
        },
    );
}

/// What the order's tab in the folder's window shows.
fn tab(root: &std::path::Path, id: &OrderId) -> Option<OrderSeen> {
    let controller = window_of(root)?;
    ide_ui_factory::probe::order(controller.handle(), controller.context().factory_ui(), id)
}

/// "Starten" makes the draft an order of the server, whose tab opens and comes to show the builder's question.
fn start(root: PathBuf) {
    if !press(&root, DraftControl::Start) {
        return give_up(SCENARIO, "the draft has \"Starten\"");
    }
    let probe = root.clone();
    let asked = move || {
        let id = the_order(&probe)?;
        let texts = tab(&probe, &id)?.texts;
        texts.iter().any(|text| text == QUESTION).then_some(id)
    };
    wait_for_within(STATIONS, asked, move |id| {
        let Some(id) = id else {
            let seen = the_order(&root).and_then(|id| tab(&root, &id));
            let detail = format!("{seen:?}, claude started with {:?}", stand_in().args());
            return give_up_saying(SCENARIO, "the order's tab shows the builder's question", detail);
        };
        answer(root, id);
    });
}

/// The answer from the order's tab reaches the builder in the server, and the order no longer waits on it.
fn answer(root: PathBuf, id: OrderId) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    if let Some(window) = controller.window() {
        snapshot(&window, "leitstand-server-question");
    }
    let (window, ui) = (controller.handle(), controller.context().factory_ui());
    let sent = ide_ui_factory::probe::answer_order(window, ui, &id, ANSWER);
    let probe = (root.clone(), id.clone());
    wait_within(
        STATIONS,
        move || {
            let heard = stand_in()
                .answer_to("q1")
                .is_some_and(|a| a.to_string().contains(ANSWER));
            let send = t("Antwort senden");
            heard && tab(&probe.0, &probe.1).is_some_and(|seen| !seen.buttons.iter().any(|(title, _)| title == send))
        },
        move |ok| {
            check(
                "the answer from the order's tab reaches the builder and the order goes on",
                sent && ok,
                format!("{:?}, {:?}", stand_in().answer_to("q1"), tab(&root, &id)),
            );
            abort(root, id);
        },
    );
}

fn abort(root: PathBuf, id: OrderId) {
    let command = Command::Abort(id.clone());
    factory(&crate::context::app(), &root).command(command, Box::new(drop));
    let tone = move || {
        factory(&crate::context::app(), &root)
            .order(&id)
            .map(|order| order.tone())
    };
    let probe = tone.clone();
    wait_within(
        STATIONS,
        move || probe() == Some(Tone::Aborted),
        move |ended| {
            check("aborting ends the order in the server", ended, format!("{:?}", tone()));
            finish(SCENARIO);
        },
    );
}
