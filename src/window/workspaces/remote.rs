//! Remote workspaces in a window's group (E25, E202): "+" of the workspaces panel asks for the machine in a sheet and
//! opens it beside the others with a terminal there, or brings forward the one that works there already; the context
//! menu of its row opens, closes and edits its connection.

use std::rc::Rc;

use ide_remote::Target;
use ide_ui_common::workspace_host::TabKind;
use ide_ui_workspaces::panel::RemoteAction;
use objc2::MainThreadOnly;
use objc2::rc::{Retained, Weak};

use crate::window::WindowController;

/// Asks for the machine of a new remote workspace in a sheet of `controller`'s window and opens it in its group.
pub(crate) fn ask_for_machine(controller: &WindowController) {
    let Some(ns_window) = controller.window() else { return };
    let owner = Weak::from(controller);
    let cx = Rc::clone(controller.context());
    controller
        .context()
        .remotes()
        .ask(&ns_window, None, move |target, password| {
            if !password.is_empty() {
                cx.remotes().keep_password(&target, &password);
            }
            if let Some(owner) = owner.load() {
                let cx = Rc::clone(owner.context());
                open_remote(&owner, target.clone(), move || cx.remotes().create(target));
            }
        });
}

/// Opens a remote workspace on `target`'s machine in `front`'s group, after the one that shows, or in a window of its
/// own while workspaces are off, with a terminal there, and connects it; a workspace that works there already comes
/// forward instead.
/// `make` gives the workspace's machine and copy, made only when no window works there yet.
pub(crate) fn open_remote(
    front: &WindowController,
    target: Target,
    make: impl FnOnce() -> Rc<ide_ui_remote::Remote>,
) -> Retained<WindowController> {
    let cx = Rc::clone(front.context());
    if let Some(open) = cx
        .windows()
        .find(|w| !w.is_closed() && crate::window::remote_of(w).is_some_and(|remote| remote.target() == target))
    {
        if super::enabled() && cx.workspaces().of(front.id()).contains(open.id().get()) {
            super::show(&open);
        }
        open.bring_to_front();
        return open;
    }
    let remote = make();
    remote.connect();
    let controller = if super::enabled() {
        let controller = WindowController::new(&cx, front.mtm(), Some(remote.base.clone()));
        crate::window::refresh_agent_choices(&cx);
        cx.workspaces()
            .update(front.id(), |group| group.add(controller.id().get(), None));
        super::show(&controller);
        controller
    } else {
        WindowController::open_new(&cx, front.mtm(), Some(remote.base.clone()))
    };
    let welcome: Vec<_> = controller
        .tabs()
        .documents()
        .into_iter()
        .filter(|document| document.kind == TabKind::Welcome)
        .map(|document| document.id)
        .collect();
    cx.beyond().terminals.open(&controller, None);
    for id in welcome {
        controller.tabs().close(id);
    }
    crate::window::record::changed();
    controller
}

/// Does `action` to the connection of `controller`'s remote workspace.
pub(super) fn act(controller: &WindowController, action: RemoteAction) {
    let Some(remote) = crate::window::remote_of(controller) else {
        return;
    };
    match action {
        RemoteAction::Reconnect => remote.connect(),
        RemoteAction::Disconnect => remote.disconnect(),
        RemoteAction::Edit => edit(controller, &remote),
        RemoteAction::Server => remote.manage_server(),
    }
}

/// Asks in a sheet where `remote` connects to from now on, filled with its machine now.
fn edit(controller: &WindowController, remote: &Rc<ide_ui_remote::Remote>) {
    let Some(ns_window) = controller.window() else { return };
    let cx = Rc::clone(controller.context());
    let weak = Rc::downgrade(remote);
    let current = remote.target();
    controller
        .context()
        .remotes()
        .ask(&ns_window, Some(&current), move |target, password| {
            if !password.is_empty() {
                cx.remotes().keep_password(&target, &password);
            }
            if let Some(remote) = weak.upgrade() {
                remote.retarget(target);
                crate::window::record::changed();
            }
        });
}
