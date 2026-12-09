//! What the self-test reads from and does with the settings window, kept out of its production code.

/// What the self-test reads from and does with the settings window; it finds the state through the host.
pub mod selftest {
    use objc2::Message;
    use objc2::rc::Retained;
    use objc2::{DefinedClass, MainThreadMarker};
    use objc2_app_kit::{NSPanel, NSWindow};

    use crate::{State, agent, agents, ci, host, show_tab, stored_rules, terminal};

    pub use crate::agent::{AgentSettings, List as AgentList, selftest as agent_selftest};
    pub use crate::ci::{List as CiList, selftest as ci_selftest};
    pub use crate::commit_message::selftest as commit_message_selftest;
    pub use crate::editor::shown as editor_switches;
    pub use crate::general::switch_on as general_switch;
    pub use crate::predict::{LocalShown, local_shown as prediction_local, shown as prediction_shown};
    pub use crate::servers::selftest as servers_selftest;

    /// Where the language servers page sits in the sidebar.
    const SERVERS_TAB: isize = 6;
    /// Where the Terminal page sits in the sidebar.
    pub const TERMINAL_TAB: isize = 1;
    /// The tag above which the dictation tab's transcription menu counts the local models.
    #[cfg(feature = "dictation")]
    pub const DICTATION_LOCAL: isize = crate::dictation::LOCAL;

    /// The settings window, if it was opened.
    pub fn window() -> Option<Retained<NSWindow>> {
        crate::window(&host::host().state())
    }

    /// The controller that shows one page of the settings window at a time, once the window was built.
    pub fn tabs() -> Option<Retained<objc2_app_kit::NSTabViewController>> {
        let state = host::host().state();
        let sidebar = state.settings_window.sidebar.borrow();
        sidebar.as_ref().map(|sidebar| sidebar.tabs().retain())
    }

    /// The list of pages in the settings window's sidebar, once the window was built.
    pub fn sidebar() -> Option<Retained<objc2_app_kit::NSTableView>> {
        let state = host::host().state();
        let sidebar = state.settings_window.sidebar.borrow();
        sidebar
            .as_ref()
            .and_then(|sidebar| sidebar.table().map(|table| table.retain()))
    }

    /// Shows the page at `index` as a click on its row in the sidebar does.
    pub fn select_page(index: isize) {
        let state = host::host().state();
        if let Some(sidebar) = state.settings_window.sidebar.borrow().as_ref() {
            sidebar.select(index);
        }
    }

    /// Brings the settings window to the front on its own agent's tab.
    pub fn show_agent(mtm: MainThreadMarker) {
        crate::show_agent(&host::host().state(), mtm);
    }

    /// Brings the settings window to the front on its Agents tab.
    pub fn show_agents(mtm: MainThreadMarker) {
        crate::show_agents(&host::host().state(), mtm);
    }

    /// Brings the settings window to the front on the tab of edit prediction.
    pub fn show_prediction(mtm: MainThreadMarker) {
        crate::show_prediction(&host::host().state(), mtm);
    }

    /// Brings the settings window to the front on its language servers tab.
    pub fn show_servers(mtm: MainThreadMarker) {
        show_tab(&host::host().state(), mtm, SERVERS_TAB);
    }

    /// Brings the settings window to the front on its Terminal tab.
    pub fn show_terminal(mtm: MainThreadMarker) {
        show_tab(&host::host().state(), mtm, TERMINAL_TAB);
    }

    /// The language servers tab of the settings window, once it was built.
    pub fn servers_tab(state: &State) -> Option<Retained<crate::servers::ServersSettings>> {
        crate::servers_tab(state)
    }

    /// The Terminal tab's switches by the action each sends, with the setting it stores and its title.
    pub fn terminal_switches() -> Vec<(objc2::runtime::Sel, ide_core::settings::Key<bool>, &'static str)> {
        terminal::switches()
            .into_iter()
            .map(|switch| (switch.action, switch.key, switch.title))
            .collect()
    }

    /// The list of Claude's stored rules in the Agents tab, once the settings window was built.
    pub fn stored_rules() -> Option<Retained<stored_rules::StoredRules>> {
        crate::agents_tab_now(&host::host().state()).map(|agents| agents.stored_rules())
    }

    /// What the Agents tab shows, line by line.
    pub fn agents_lines() -> Vec<String> {
        crate::agents_tab_now(&host::host().state())
            .map(|agents| agents.lines())
            .unwrap_or_default()
    }

    /// Opens the ACP registry's window as the Agents tab's button does; the window and the ids it lists.
    pub fn open_register() -> Option<(Retained<NSPanel>, Vec<String>)> {
        agents::open_register(&*crate::agents_tab_now(&host::host().state())?);
        agents::register_window()
    }

    pub use crate::agents::register_window;

    /// The CI tab of the open settings window.
    pub fn ci_tab() -> Option<Retained<ci::CiSettings>> {
        host::host()
            .state()
            .settings_window
            .window
            .borrow()
            .as_ref()
            .map(|(_, controller)| controller.ivars().ci.clone())
    }

    /// The Agent tab of the open settings window.
    pub fn agent_tab() -> Option<Retained<agent::AgentSettings>> {
        host::host()
            .state()
            .settings_window
            .window
            .borrow()
            .as_ref()
            .map(|(_, controller)| controller.ivars().agent.clone())
    }

    /// The keys the open dictation tab shows: one line per provider.
    #[cfg(feature = "dictation")]
    pub fn dictation_keys() -> Vec<String> {
        host::host()
            .state()
            .settings_window
            .window
            .borrow()
            .as_ref()
            .map(|(_, controller)| crate::dictation::key_lines(&controller.ivars().dictation))
            .unwrap_or_default()
    }

    /// Whether the open dictation tab offers Lowspeak's choices and shows a missing model's download.
    #[cfg(feature = "dictation")]
    pub fn dictation_rows() -> (bool, bool) {
        host::host()
            .state()
            .settings_window
            .window
            .borrow()
            .as_ref()
            .map(|(_, controller)| crate::dictation::rows_shown(&controller.ivars().dictation))
            .unwrap_or_default()
    }

    /// Brings the settings window to the front on its dictation tab.
    #[cfg(feature = "dictation")]
    pub fn show_dictation(mtm: MainThreadMarker) {
        show_tab(&host::host().state(), mtm, crate::DICTATION_TAB);
    }
}
