//! Running tests and the commands of containers.

use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, sel};
use objc2_app_kit::NSMenuItem;

use super::{Commands, Of, tag_of};
use crate::window::WindowController;
use crate::window::beyond::TestCommand;

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ToolCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEToolCommands"]
    #[ivars = Of]
    pub(super) struct ToolCommands;

    impl ToolCommands {
        #[unsafe(method(ideTestRunAtCursor:))]
        fn run_test_at_cursor(&self, _sender: Option<&AnyObject>) {
            self.run_tests(TestCommand::RunAtCursor);
        }

        #[unsafe(method(ideTestDebugAtCursor:))]
        fn debug_test_at_cursor(&self, _sender: Option<&AnyObject>) {
            self.run_tests(TestCommand::DebugAtCursor);
        }

        #[unsafe(method(ideTestRerun:))]
        fn rerun_tests(&self, _sender: Option<&AnyObject>) {
            self.run_tests(TestCommand::Rerun);
        }

        #[unsafe(method(ideTestRunAll:))]
        fn run_all_tests(&self, _sender: Option<&AnyObject>) {
            self.run_tests(TestCommand::RunAll);
        }

        #[unsafe(method(ideContainerCommand:))]
        fn container_command(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                let tools = &window.context().beyond().tools;
                tools.container_command(window, tag_of(sender));
            });
        }
    }
);

impl ToolCommands {
    fn run_tests(&self, command: TestCommand) {
        self.ivars()
            .act(|window| window.context().beyond().tools.run_tests(window, command));
    }
}

impl Commands for ToolCommands {
    fn works(window: &WindowController, action: Sel, item: &NSMenuItem) -> bool {
        let tools = &window.context().beyond().tools;
        action != sel!(ideContainerCommand:) || tools.container_command_works(window, item)
    }
}
