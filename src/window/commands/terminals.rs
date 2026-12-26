//! Opening terminals and the commands of the terminal in front.

use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class};
use objc2_app_kit::{NSMenuItem, NSToolbarItem};

use super::{Commands, Of, tag_of};
use crate::window::beyond::TerminalCommand;
use crate::window::{WindowController, toolbar};

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `TerminalCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETerminalCommands"]
    #[ivars = Of]
    pub(super) struct TerminalCommands;

    impl TerminalCommands {
        #[unsafe(method(ideNewTerminal:))]
        fn new_terminal(&self, _sender: Option<&AnyObject>) {
            self.ivars().act_when_ready(|window| {
                window
                    .tabs()
                    .at_end(|| window.context().beyond().terminals.open(window, None));
            });
        }

        #[unsafe(method(ideTerminalCommand:))]
        fn from_menu(&self, sender: Option<&AnyObject>) {
            self.perform(TerminalCommand::Menu, sender);
        }

        #[unsafe(method(ideTerminalContextCommand:))]
        fn from_context_menu(&self, sender: Option<&AnyObject>) {
            self.perform(TerminalCommand::ContextMenu, sender);
        }

        #[unsafe(method(performTextFinderAction:))]
        fn from_text_finder(&self, sender: Option<&AnyObject>) {
            self.perform(TerminalCommand::TextFinder, sender);
        }

        #[unsafe(method(termClear:))]
        fn clear(&self, _sender: Option<&AnyObject>) {
            self.perform(TerminalCommand::Clear, None);
        }

        #[unsafe(method(ideToggleInputField:))]
        fn toggle_input_field(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(item) = sender.and_then(|sender| sender.downcast_ref::<NSToolbarItem>()) {
                    toolbar::toggle_field(window, item);
                }
            });
        }
    }
);

impl TerminalCommands {
    fn perform(&self, command: TerminalCommand, sender: Option<&AnyObject>) {
        self.ivars().act(|window| {
            let terminals = &window.context().beyond().terminals;
            terminals.perform(window, command, tag_of(sender));
        });
    }
}

impl Commands for TerminalCommands {
    fn works(window: &WindowController, _action: Sel, item: &NSMenuItem) -> bool {
        let terminals = &window.context().beyond().terminals;
        terminals.validate(window, item).unwrap_or(true)
    }
}
