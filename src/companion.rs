//! Dango's part of the iPhone companion, whose Mac side lives in the shared `ide-ui-companion`: the setting that turns
//! it on, and the orders and CI only Dango has (`orders`, `ci`), which the shared crate reaches through the app's host.

mod ci;
mod orders;

use std::path::Path;
use std::rc::Rc;

use ide_companion::{Action, CiSummary, Kind, Session, Status, Want};
use ide_core::settings::{Declared, Key, Settings, Sharing};
use ide_factory::Condition;
use ide_factory::panel::Row;
use ide_ui_companion::Answer;
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::context::AppContext;
use crate::window::WindowController;

pub(crate) use ide_ui_companion::entitled;

/// Whether the iPhone app may see and steer this Mac; off, the Mac writes nothing to iCloud and reads no commands.
pub(crate) const ENABLED: Key<bool> = Key::user("iphoneCompanion", Sharing::PerMac, || false);

/// The settings of the iPhone link, for the registry of every setting.
pub(crate) const SETTINGS: &[Declared] = &[ENABLED.declared()];

/// Starts the link as the app launched, if the user turned it on.
pub(crate) fn launched(mtm: MainThreadMarker) {
    ide_ui_companion::launched(Settings::load_user().get(&ENABLED), mtm);
}

/// The settings `names` changed; turning the link on starts it, turning it off takes this Mac off the iPhone.
pub(crate) fn settings_changed(names: &[String]) {
    if names.iter().any(|name| name == ENABLED.declared().name) {
        ide_ui_companion::set_enabled(Settings::load_user().get(&ENABLED));
    }
}

/// The window of workspace `workspace`, as the iPhone knows it among this Mac's (`prefix`).
pub(crate) fn find_controller(cx: &AppContext, prefix: &str, workspace: &str) -> Option<Retained<WindowController>> {
    let workspace = ide_ui_companion::find_workspace(cx.companion(), prefix, workspace)?;
    cx.windows()
        .get(ide_ui_common::workbench::window_of(workspace.id()).get())
}

/// Carries out an order's or the CI's action.
pub(crate) fn act(cx: &Rc<AppContext>, prefix: &str, action: &Action, answer: Answer) {
    match action {
        Action::RerunCi { workspace, run } => ci::rerun(cx, prefix, workspace, run, answer),
        Action::FixCi { workspace, job } => ci::fix(cx, prefix, workspace, job, answer),
        Action::Order { session, act } => orders::act(cx, prefix, session, act, answer),
        Action::NewOrder { workspace, text } => orders::new_order(cx, prefix, workspace, text, answer),
        _ => answer.refuse(splat_i18n::t("Das kann diese App auf dem Mac nicht.")),
    }
}

/// Answers a fetch of an order or the CI.
pub(crate) fn fetch(cx: &Rc<AppContext>, prefix: &str, want: &Want, answer: Answer) {
    match want {
        Want::Ci { workspace } => ci::runs(cx, prefix, workspace, answer),
        Want::JobLog { workspace, job } => ci::log(cx, prefix, workspace, job, answer),
        Want::Order { session } => orders::order(cx, prefix, session, answer),
        Want::OrderDiff { session, file } => orders::diff(cx, prefix, session, file, answer),
        _ => answer.refuse(splat_i18n::t("Das kann diese App auf dem Mac nicht.")),
    }
}

/// The state of `controller`'s CI, as the iPhone shows it beside the workspace.
pub(crate) fn ci_summary(controller: &WindowController) -> Option<CiSummary> {
    crate::ci_panel::head_state(controller).map(|(state, word)| CiSummary {
        status: ci_status(state),
        text: word.to_owned(),
    })
}

/// Where a CI run or job stands, as the iPhone shows it.
pub(crate) fn ci_status(state: ide_ci::State) -> Status {
    match state {
        ide_ci::State::Queued | ide_ci::State::Running => Status::Running,
        ide_ci::State::Failed => Status::Failed,
        ide_ci::State::Manual => Status::Waiting,
        ide_ci::State::Success | ide_ci::State::Cancelled | ide_ci::State::Skipped | ide_ci::State::Neutral => {
            Status::Idle
        }
    }
}

/// The orders of the folder `root`, as sessions of workspace `workspace`.
pub(crate) fn orders_of(cx: &AppContext, root: &Path, workspace: &str) -> Vec<Session> {
    let Some(panel) = cx.leitstand().panel(root) else {
        return Vec::new();
    };
    panel
        .groups()
        .iter()
        .flat_map(|(_, rows)| rows)
        .filter_map(|row| order(row, workspace))
        .collect()
}

fn order(row: &Row, workspace: &str) -> Option<Session> {
    if *row.condition() == Condition::Aborted {
        return None;
    }
    let status = orders::status_of(row.station(), row.condition());
    Some(Session {
        id: format!("{workspace}-order-{}", row.id()),
        workspace: workspace.to_owned(),
        kind: Kind::Order,
        title: row.title().to_owned(),
        detail: ide_leitstand::model::words::status(row.station(), row.condition(), row.held()),
        status,
        agent: row.agent().map(str::to_owned),
        finished: 0,
    })
}
