//! Starting agent sessions and what the session in front shows.

use ide_ui_agent::work::Part;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, sel};
use objc2_app_kit::{NSMenuItem, NSMenuToolbarItem};
use objc2_foundation::NSString;

use super::{Commands, Of, tag_of};
use crate::window::{WindowController, agent_choices, toolbar, worktree_thread};

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `AgentCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentCommands"]
    #[ivars = Of]
    pub(super) struct AgentCommands;

    impl AgentCommands {
        #[unsafe(method(ideNewAgent:))]
        fn new_agent(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(button) = sender.and_then(|sender| sender.downcast_ref::<NSMenuToolbarItem>()) {
                    toolbar::agent_clicked(window, button);
                }
            });
        }

        #[unsafe(method(ideNewClaudeThread:))]
        fn new_claude_thread(&self, _sender: Option<&AnyObject>) {
            self.ivars().act_when_ready(|window| {
                window.tabs().at_end(|| {
                    if let Some(tab) = ide_ui_agent::open_tab(window.context().agent(), window, None) {
                        tab.focus_composer();
                    }
                });
            });
        }

        #[unsafe(method(ideNewAcpThread:))]
        fn new_acp_thread(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                let index = index_of(tag_of(sender));
                window.folder().when_ready(move |window| {
                    window.tabs().at_end(|| {
                        if let Some(tab) = ide_ui_agent::open_preset(window.context().agent(), window, index) {
                            tab.focus_composer();
                        }
                    });
                });
            });
        }

        #[unsafe(method(ideNewOwnThread:))]
        fn new_own_thread(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                let item = sender.and_then(|sender| sender.downcast_ref::<NSMenuItem>());
                let represented = item.and_then(|item| item.representedObject()?.downcast::<NSString>().ok());
                let choice = represented.and_then(|text| ide_ui_agent::own_menu_choice(&text.to_string()));
                window.folder().when_ready(|window| {
                    window.tabs().at_end(|| {
                        if let Some(tab) = ide_ui_agent::open_own(window.context().agent(), window, choice) {
                            tab.focus_composer();
                        }
                    });
                });
            });
        }

        #[unsafe(method(ideNewWorktreeThread:))]
        fn new_worktree_thread(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                let index = index_of(tag_of(sender));
                (window.folder()).when_ready(move |window| worktree_thread::ask_and_open(window, index));
            });
        }

        #[unsafe(method(ideOpenAgentSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| ide_ui_settings::show_agent(window.context().settings(), self.mtm()));
        }

        #[unsafe(method(ideFocusClaude:))]
        fn focus(&self, _sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| ide_ui_agent::toggle_focus(window.context().agent(), window));
        }

        #[unsafe(method(ideShowSessionSubagents:))]
        fn show_subagents(&self, _sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| ide_ui_agent::show_work(window.context().agent(), window, Part::Subagents));
        }

        #[unsafe(method(ideShowSessionBackground:))]
        fn show_background(&self, _sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| ide_ui_agent::show_work(window.context().agent(), window, Part::Background));
        }

        #[unsafe(method(idePlanComment:))]
        fn comment_on_plan(&self, _sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| ide_ui_agent::plan::comment_from_keyboard(window.context().agent(), window));
        }
    }
);

impl Commands for AgentCommands {
    fn works(window: &WindowController, action: Sel, item: &NSMenuItem) -> bool {
        let agent = window.context().agent();
        match action {
            a if a == sel!(idePlanComment:) => ide_ui_agent::plan::keyboard_target(agent, window).is_some(),
            a if a == sel!(ideShowSessionSubagents:) => ide_ui_agent::can_show_work(agent, window, Part::Subagents),
            a if a == sel!(ideShowSessionBackground:) => ide_ui_agent::can_show_work(agent, window, Part::Background),
            a if a == sel!(ideNewWorktreeThread:) => {
                let choices = agent_choices::for_window(window);
                let usable = choices.worktree.get(index_of(item.tag()));
                usable.is_some_and(|(_, usable, _)| *usable) && worktree_thread::can_start(window)
            }
            a if a == sel!(ideNewAcpThread:) => {
                let choices = agent_choices::for_window(window);
                let usable = choices.presets.get(index_of(item.tag()));
                usable.is_some_and(|(_, usable)| *usable)
            }
            _ => true,
        }
    }
}

/// The place in the menu's list that `tag` stands for; one past every list for the tag of no item.
fn index_of(tag: isize) -> usize {
    usize::try_from(tag).unwrap_or(usize::MAX)
}
