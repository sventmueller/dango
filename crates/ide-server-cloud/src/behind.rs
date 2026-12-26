//! Which of the server's agent sessions runs behind which tab.

use ide_companion::{Backing, Kind};
use ide_server_agents::sessions::Agent;
use ide_server_tabs::Tab;

use super::Host;

/// Whether `agent` runs behind `tab`: by the number the server keeps, the agent's id for it, or, before the agent
/// named it, the thread the client's tab shares with it.
pub(crate) fn backs(agent: &Agent, tab: &Tab) -> bool {
    if tab.kind != Kind::Agent {
        return false;
    }
    let named = match &tab.backing {
        Backing::Agent(conversation) => !conversation.is_empty() && agent.thread.session() == Some(conversation),
        Backing::Terminal(_) => return false,
        Backing::Client => false,
    };
    let thread = (tab.client.as_ref()).and_then(|client| client.thread.as_deref());
    tab.session == Some(agent.id) || named || thread == Some(agent.thread.id().to_string().as_str())
}

pub(crate) fn runs(agents: &[Agent], tab: &Tab) -> bool {
    backing(agents, tab).is_some()
}

pub(crate) fn backing<'a>(agents: &'a [Agent], tab: &Tab) -> Option<&'a Agent> {
    agents.iter().find(|agent| backs(agent, tab))
}

/// The permission modes the client that shows `agent` reports for its tab, which alone knows Plan+.
pub(crate) fn client_modes(hub: &dyn Host, agent: &Agent) -> Option<Vec<ide_companion::ModeChoice>> {
    let kept = hub.tabs().kept();
    let shown = (kept.workspaces.into_iter())
        .filter(|workspace| workspace.live.is_some())
        .flat_map(|workspace| workspace.tabs);
    shown
        .filter(|tab| backs(agent, tab))
        .find_map(|tab| tab.client.map(|client| client.modes).filter(|modes| !modes.is_empty()))
}
