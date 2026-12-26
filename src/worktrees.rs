//! Worktree threads (I1) as the app reaches them: `ide_ui_git::worktrees`, and the AI tab that opens once a new
//! thread's worktree is made.

use ide_ui_agent::Agent;

pub(crate) use ide_ui_git::worktrees::*;

use crate::window::WindowController;

pub(crate) mod setup;

/// Opens an AI tab whose session runs the thread's agent in the worktree of `tree`.
pub(crate) fn open_thread(controller: &WindowController, tree: &ThreadTree) {
    let agent = Agent::of_thread(&tree.agent);
    #[cfg(feature = "selftest")]
    if agent == Agent::Claude && std::env::var_os("IDE_SELFTEST").is_some() {
        ide_ui_agent::probe::open_replay_in(controller, tree.path.clone(), &tree.title);
        return;
    }
    if let Some(tab) = ide_ui_agent::open_agent_in(
        controller.context().agent(),
        controller,
        agent,
        tree.path.clone(),
        Some(&tree.title),
    ) {
        tab.focus_composer();
    }
}
