//! The workspaces and agent tabs the iPhone names, and why a command about one was refused.

use std::rc::Rc;

use ide_ui_common::workspace_host::{Trust, Workspace};
use splat_i18n::t;

use crate::host::{sidebar_host, trust_policy_host};
use crate::snapshot::{agent_session, workspace_id};
use crate::state::State;

/// Why a command about a workspace found none.
pub fn no_workspace() -> &'static str {
    t("Der Arbeitsbereich ist auf dem Mac nicht mehr offen.")
}

/// Whether a new thread or terminal may start in `workspace` and its terminals take lines.
pub(crate) fn runs(workspace: Workspace) -> bool {
    workspace.is_trusted() || trust_policy_host().runs_untrusted()
}

/// Why a command that runs something in a workspace was refused.
pub fn not_trusted() -> &'static str {
    t("Dem Ordner ist auf dem Mac noch nicht vertraut.")
}

/// The open workspace the iPhone knows as `workspace`.
pub fn find_workspace(cx: &State, prefix: &str, workspace: &str) -> Option<Workspace> {
    sidebar_host()
        .workspaces()
        .into_iter()
        .find(|w| workspace_id(cx, prefix, *w) == workspace)
}

/// The agent tab the iPhone knows as `session`, with its workspace.
pub fn find_tab(cx: &State, prefix: &str, session: &str) -> Option<(Workspace, Rc<ide_ui_agent::AgentTab>)> {
    sidebar_host().workspaces().into_iter().find_map(|workspace| {
        let id = workspace_id(cx, prefix, workspace);
        ide_ui_agent::of_workspace(cx.agents(), &workspace)
            .into_iter()
            .find(|tab| agent_session(&id, tab).as_deref() == Some(session))
            .map(|tab| (workspace, tab))
    })
}
