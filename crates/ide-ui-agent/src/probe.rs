//! The self-test's one way into the agent tabs, their timelines, the Agents panel and plans: queries that say what
//! is shown as plain values, and actions named after what the user does. The hooks behind it live in the
//! `selftest_probe` modules of the files they read, and in the `probe` modules of the crates the tab is made of.

use std::rc::Rc;

use ide_ui_common::workspace_host::AsWorkspace;

use crate::tab::AgentTab;

mod tab;
mod timeline;

pub use tab::{Inspection, TabMenu, TabProbe};
pub use timeline::TimelineProbe;

pub use crate::cards::Part;
pub use crate::cards::request::{ALLOW_ALWAYS, ALLOW_ONCE, DENY};
#[cfg(feature = "checkpoints")]
pub use crate::checkpoint::review::selftest_probe::{
    close_turn_review, open_turn_review, reject_turn_parts, toggle_turn_part, turn_bar_text, turn_rejection_undoable,
    turn_review_attached, turn_review_open, turn_review_parent, turn_review_parts, undo_turn_rejection,
};
#[cfg(feature = "checkpoints")]
pub use crate::checkpoint::selftest_probe::{
    checkpoint_folder, finish_folder_checkpoint, forget_folder_checkpoints, rewind_folder,
};
pub use crate::context_view::cost_text;
pub use crate::context_view::selftest_probe::{
    Seen as ContextSeen, click as click_context, close as close_context, seen as context_seen,
};
pub use crate::measures::{INPUT_INSET, INPUT_WIDTH};
pub use crate::rewind_actions::selftest_probe::{alerts_seen, answer_alerts};
pub use crate::selftest_probe::{
    agent_searches, answer_height, answer_text, browser_context, finished_notice_delay, notifications_posted,
    terminal_context,
};
pub use crate::tab::SIDE_MARGIN;
pub use crate::usage::selftest_probe::inject as inject_usage;
pub use ide_session::stand_in::{
    set_test_codex, set_test_launch, set_test_opencode, set_test_program as set_test_claude, set_test_register,
};
pub use ide_ui_agent_kit::figures::is_dark;

/// The Agents panel of a workspace's window.
pub mod panel {
    pub use crate::agent_panel::selftest_probe::{
        Inspection, claude_config_dir, edges, inspect, is_bookmarked, open_session_row, session_details, session_menu,
        shown_titles,
    };
}

/// Plans in their cards and documents, their comment popover and specifications.
pub mod plan {
    pub use crate::plan::selftest_probe::*;
}

/// Whether the answers asked for the figure `key`.
pub fn asked_for_figure(key: &splat_render::js::Key) -> bool {
    ide_ui_agent_kit::probe::asked_for_figure(&crate::host::state().kit, key)
}

/// The name of the agent that took the thread of `tab`, as its note says.
pub fn handed_to(tab: &AgentTab) -> Option<String> {
    ide_session::handover::handed_to(tab.thread_id().as_str())
}

/// What the self-test reads from `tab` and does with it.
pub fn tab(tab: &AgentTab) -> TabProbe<'_> {
    TabProbe::of(tab)
}

/// What the self-test reads from `tab`'s timeline and does with it.
pub fn timeline(tab: &AgentTab) -> TimelineProbe<'_> {
    TimelineProbe::of(tab.conversation())
}

/// Opens an AI tab in `cwd` titled `title` that plays recordings instead of running `claude`.
pub fn open_replay_in(controller: &(impl AsWorkspace + ?Sized), cwd: std::path::PathBuf, title: &str) -> Rc<AgentTab> {
    let controller = &controller.as_workspace();
    let state = crate::host::state();
    let tab = tab::open_replay_in(controller, &state, cwd);
    tab.set_custom_title(&state, title);
    state.agent_tabs.tabs.borrow_mut().push(tab.clone());
    crate::agent_panel::changed(&state, controller);
    tab
}

/// Opens an agent tab that plays recordings instead of running `claude`.
pub fn open_replay(controller: &(impl AsWorkspace + ?Sized)) -> Option<Rc<AgentTab>> {
    let controller = &controller.as_workspace();
    let state = crate::host::state();
    let tab = tab::open_replay(controller, &state)?;
    state.agent_tabs.tabs.borrow_mut().push(tab.clone());
    crate::agent_panel::changed(&state, controller);
    Some(tab)
}
