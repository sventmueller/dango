//! Going through the workspaces of the window's group.

use ide_ui_central::DraftCommand;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, sel};
use objc2_app_kit::NSMenuItem;

use super::{Commands, Of};
use crate::window::beyond::CentralList;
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

        #[unsafe(method(ideShowCentral:))]
        fn show_central(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(workspaces::show_central);
        }

        #[unsafe(method(ideMessageCentral:))]
        fn message_central(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(workspaces::write_to_central);
        }

        #[unsafe(method(ideCentralTasks:))]
        fn central_tasks(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| workspaces::show_list(window, CentralList::Tasks));
        }

        #[unsafe(method(ideCentralPlans:))]
        fn central_plans(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| workspaces::show_list(window, CentralList::Plans));
        }

        #[unsafe(method(ideSendDraft:))]
        fn send_draft(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| workspaces::do_with_draft(window, DraftCommand::Send));
        }

        #[unsafe(method(ideAttachToDraft:))]
        fn attach_to_draft(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| workspaces::do_with_draft(window, DraftCommand::Attach));
        }

        #[unsafe(method(ideDiscardDraft:))]
        fn discard_draft(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| workspaces::do_with_draft(window, DraftCommand::Discard));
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
            && match action {
                a if a == sel!(ideNewWorkspace:) => true,
                a if [
                    sel!(ideShowCentral:),
                    sel!(ideMessageCentral:),
                    sel!(ideCentralTasks:),
                    sel!(ideCentralPlans:),
                ]
                .contains(&a) =>
                {
                    window.context().central().pinned().is_some()
                }
                a if a == sel!(ideSendDraft:) => workspaces::draft_can(window, DraftCommand::Send),
                a if a == sel!(ideAttachToDraft:) => workspaces::draft_can(window, DraftCommand::Attach),
                a if a == sel!(ideDiscardDraft:) => workspaces::draft_can(window, DraftCommand::Discard),
                _ => workspaces::may_step(window),
            }
    }
}
