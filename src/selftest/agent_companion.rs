//! The step of the `agent` scenario for the iPhone's commands about CI, orders (E254) and a thread's checkpoints,
//! carried out here.

use ide_companion::{Action, Kind, OrderAct, Want};

use super::agent::NAME;
use super::check;
use crate::window::WindowController;

/// The iPhone's CI, order and checkpoint commands reach the window's workspace, whose project has no forge and no
/// orders, and a workspace this Mac does not know is refused.
pub(super) fn run(controller: &WindowController) {
    const PREFIX: &str = "selftest";
    let cx = controller.context();
    let snapshot = ide_ui_companion::snapshot(cx.companion(), "Mac", PREFIX);
    let Some(workspace) = snapshot.workspaces.first().map(|w| w.id.clone()) else {
        return super::give_up(NAME, "the companion snapshot lists the window's workspace");
    };
    let order = format!("{workspace}-order");
    let actions = [
        Action::Fetch(Want::Ci {
            workspace: workspace.clone(),
        }),
        Action::Fetch(Want::JobLog {
            workspace: workspace.clone(),
            job: "1-2".into(),
        }),
        Action::RerunCi {
            workspace: workspace.clone(),
            run: "1".into(),
        },
        Action::FixCi {
            workspace: workspace.clone(),
            job: "1-2".into(),
        },
        Action::Fetch(Want::Order { session: order.clone() }),
        Action::Fetch(Want::OrderDiff {
            session: order.clone(),
            file: "README.md".into(),
        }),
        Action::Order {
            session: order,
            act: OrderAct::Approve,
        },
    ];
    let threads = snapshot.sessions.iter().filter(|s| s.kind == Kind::Agent);
    let changes = threads.flat_map(|thread| {
        [
            Action::Fetch(Want::Changes {
                session: thread.id.clone(),
            }),
            Action::Fetch(Want::CheckpointDiff {
                session: thread.id.clone(),
                checkpoint: "0".into(),
                file: "README.md".into(),
            }),
        ]
    });
    let actions: Vec<Action> = actions.into_iter().chain(changes).collect();
    let heard: Vec<Vec<String>> = actions
        .iter()
        .map(|action| ide_ui_companion::probe::carry_out_here(crate::window::app().companion(), PREFIX, action))
        .collect();
    let unknown = ide_ui_companion::probe::carry_out_here(
        crate::window::app().companion(),
        PREFIX,
        &Action::NewOrder {
            workspace: format!("{PREFIX}-unknown"),
            text: "Title".into(),
        },
    );
    check(
        "the iPhone's CI and order commands reach the window, and one for a workspace this Mac lacks is refused",
        unknown.iter().any(|line| line.starts_with("refused")),
        format!("{heard:?} {unknown:?}"),
    );
}
