//! Going through the workspaces of the window's group.

use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, sel};
use objc2_app_kit::NSMenuItem;

use super::{Commands, Of};
use crate::window::{WindowController, workspaces};

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `WorkspaceCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEWorkspaceCommands"]
    #[ivars = Of]
    pub(super) struct WorkspaceCommands;

    impl WorkspaceCommands {
        #[unsafe(method(ideNewWorkspace:))]
        fn new_workspace(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(workspaces::ask_for_folder);
        }

        #[unsafe(method(ideNextWorkspace:))]
        fn next_workspace(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| workspaces::step(window, 1));
        }

        #[unsafe(method(idePreviousWorkspace:))]
        fn previous_workspace(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| workspaces::step(window, -1));
        }
    }
);

impl Commands for WorkspaceCommands {
    fn works(window: &WindowController, action: Sel, _item: &NSMenuItem) -> bool {
        workspaces::enabled()
            && (action == sel!(ideNewWorkspace:) || window.context().workspaces().of(window.id()).len() > 1)
    }
}
