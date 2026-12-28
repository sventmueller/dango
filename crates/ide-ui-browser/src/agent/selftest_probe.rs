//! What the self-test does in an agent's tab as the user would, beside any call of the agent.

use ide_ui_common::util::ns;
use ide_ui_common::workspace_host::WorkspaceId;

use super::Agents;

/// Clicks the element with the id `element` in the agent's tab in front of `workspace`; whether one is in front.
pub fn click_in_agents_tab(agents: &Agents, workspace: WorkspaceId, element: &str) -> bool {
    let Some(view) = agents.front(workspace) else {
        return false;
    };
    let script = ns(&format!("document.getElementById('{element}').click()"));
    // SAFETY: A script without a completion handler, run on the main thread the view is bound to.
    unsafe { view.web().evaluateJavaScript_completionHandler(&script, None) };
    true
}

/// A name that leads to this Mac, as a hostile server of names could answer, without asking the network.
pub const NAME_OF_THIS_MAC: &str = "this-mac.example";

/// `host` as the gate looks it up.
pub(super) fn looked_up(host: &str) -> &str {
    if host == NAME_OF_THIS_MAC { "127.0.0.1" } else { host }
}
