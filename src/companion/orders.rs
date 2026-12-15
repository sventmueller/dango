//! Orders of the Software Factory for the iPhone in the app's own runtime (E254): the folder comes from the window
//! the iPhone names, which must be trusted; reading and steering the order is `order_core`'s, shared with the server.

use std::path::PathBuf;

use ide_companion::{Detail, OrderAct};
use ide_core::explain::Explained;
use ide_factory::OrderId;

use ide_ui_common::workspace_host::AsWorkspace;
use ide_ui_companion::{Answer, no_workspace, not_trusted, workspace_id};

use super::find_controller;
use super::order_core::{self, gone};
use crate::context::AppContext;

/// The folder and workspace id of the order or draft the iPhone knows as `session`, in a trusted window.
fn folder(cx: &AppContext, prefix: &str, session: &str) -> Result<(PathBuf, String), Explained> {
    for controller in cx.windows().all().iter().filter(|c| !c.is_closed()) {
        let workspace = workspace_id(cx.companion(), prefix, controller.as_workspace());
        if !session.starts_with(&format!("{workspace}-order-")) {
            continue;
        }
        if !controller.folder().is_trusted() {
            return Err(Explained(not_trusted().to_owned()));
        }
        let root = controller.folder().project_root().ok_or_else(|| Explained(gone()))?;
        return Ok((root, workspace));
    }
    Err(Explained(gone()))
}

/// The folder and id of the order the iPhone knows as `session`, while its Leitstand runs.
fn find(cx: &AppContext, prefix: &str, session: &str) -> Result<(PathBuf, OrderId), Explained> {
    let (root, workspace) = folder(cx, prefix, session)?;
    let id = order_core::order_of(cx.leitstand(), &root, &workspace, session).ok_or_else(|| Explained(gone()))?;
    Ok((root, id))
}

pub(super) fn order(cx: &AppContext, prefix: &str, session: &str, answer: Answer) {
    answer.detail(view_of(cx, prefix, session));
}

/// The view of the order or draft the iPhone knows as `session`.
fn view_of(cx: &AppContext, prefix: &str, session: &str) -> Result<Detail, Explained> {
    folder(cx, prefix, session)
        .and_then(|(root, workspace)| order_core::view_session(cx.leitstand(), &root, &workspace, session))
}

pub(super) fn diff(cx: &AppContext, prefix: &str, session: &str, file: &str, answer: Answer) {
    answer.detail(diff_of(cx, prefix, session, file));
}

/// The diff of `file` in the order the iPhone knows as `session`.
fn diff_of(cx: &AppContext, prefix: &str, session: &str, file: &str) -> Result<Detail, Explained> {
    find(cx, prefix, session).and_then(|(root, id)| order_core::diff(cx.leitstand(), &root, &id, file))
}

pub(super) fn act(cx: &AppContext, prefix: &str, session: &str, act: &OrderAct, answer: Answer) {
    answer.done(act_on(cx, prefix, session, act));
}

/// Carries out `act` on the order or draft the iPhone knows as `session`.
fn act_on(cx: &AppContext, prefix: &str, session: &str, act: &OrderAct) -> Result<(), Explained> {
    folder(cx, prefix, session)
        .and_then(|(root, workspace)| order_core::act_session(cx, &root, &workspace, session, act))
}

pub(super) fn new_order(cx: &AppContext, prefix: &str, workspace: &str, text: &str, answer: Answer) {
    let Some(controller) = find_controller(cx, prefix, workspace) else {
        return answer.refuse(no_workspace());
    };
    if !controller.folder().is_trusted() {
        return answer.refuse(not_trusted());
    }
    let Some(root) = controller.folder().project_root() else {
        return answer.refuse(gone());
    };
    answer.done(order_core::new_order(cx, &root, text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_no_open_window_runs_is_gone() {
        let cx = AppContext::default();
        let session = "local-w1-order-o1";
        let Err(Explained(why)) = find(&cx, "local", session) else {
            panic!("no window, no order");
        };
        assert_eq!(why, gone());
        assert_eq!(view_of(&cx, "local", session).err(), Some(Explained(gone())));
        assert_eq!(
            diff_of(&cx, "local", session, "src/main.rs").err(),
            Some(Explained(gone()))
        );
        assert_eq!(
            act_on(&cx, "local", session, &OrderAct::Approve).err(),
            Some(Explained(gone()))
        );
    }
}
