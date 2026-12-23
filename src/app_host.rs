//! The app as the hosts of the `ide-ui-*` crates know it (E99): the way back to the app context and to a workspace's
//! window. What each crate asks is answered where its part of the app is, or in `crate::host`.

use std::rc::Rc;

use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;

use crate::window::{AppContext, Back, WindowController};

/// The running app, as the crates' hooks reach it: it holds the way back to the app context, so the hooks look
/// nothing up (E143).
pub(crate) struct AppHost(Back);

impl AppHost {
    pub(crate) fn new(back: Back) -> AppHost {
        AppHost(back)
    }

    /// The way back to the app context, for what may be asked from any thread.
    pub(crate) fn back(&self) -> &Back {
        &self.0
    }

    #[expect(
        clippy::expect_used,
        reason = "the app delegate exists from launch on, before anything asks for the app context"
    )]
    pub(crate) fn context(&self) -> Rc<AppContext> {
        self.try_context()
            .expect("the app delegate exists before anything asks for the app context")
    }

    pub(crate) fn try_context(&self) -> Option<Rc<AppContext>> {
        self.0.with(Rc::clone)
    }

    /// The window controller of `workspace`, as [`window`] finds it.
    pub(crate) fn window(&self, workspace: WorkspaceId) -> Option<Retained<WindowController>> {
        self.0.with(|cx| cx.windows().get(window_of(workspace).get())).flatten()
    }
}
