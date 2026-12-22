//! The agents the server starts itself for the iPhone (E301): every one installed on this machine that new tabs
//! offer, found with the login shell's `PATH` as the Mac app finds them.

use std::time::Duration;

use ide_companion::AgentOffer;
use ide_session::agents::{AcpAgent, Agent};

use crate::hub::Hub;

/// How long the list is kept before the `PATH` is searched again.
pub(crate) const KEPT: Duration = Duration::from_secs(60);

/// The agents installed on this machine, read again once they are a minute old.
pub(crate) fn offers(hub: &Hub) -> Vec<AgentOffer> {
    let home = ide_core::home();
    (hub.companion().agents())
        .get(&home, || {
            let env = hub.agents().login_environment();
            Some(installed(&candidates(), |agent| agent.installed(&env, &home)))
        })
        .unwrap_or_default()
}

/// The agent behind the iPhone's id, if it is one the server offers.
pub(crate) fn agent(id: &str) -> Option<Agent> {
    candidates()
        .into_iter()
        .find(|agent| agent.id() == id || legacy(agent) == Some(id))
}

/// The id the iPhone knew the agent by before every agent was offered.
fn legacy(agent: &Agent) -> Option<&'static str> {
    match agent {
        Agent::Codex => Some("codex"),
        _ => None,
    }
}

/// Every agent new tabs offer, in the menu's order: Claude, Codex, OpenCode, the presets over ACP and the registry's
/// entries this machine installed.
fn candidates() -> Vec<Agent> {
    let mut agents = vec![Agent::Claude, Agent::Codex, Agent::OpenCode];
    agents.extend(AcpAgent::presets().into_iter().map(Agent::Acp));
    agents.extend(AcpAgent::installed_entries().into_iter().map(Agent::Acp));
    agents.retain(Agent::offered);
    agents
}

fn installed(agents: &[Agent], is_installed: impl Fn(&Agent) -> bool) -> Vec<AgentOffer> {
    (agents.iter())
        .filter(|agent| is_installed(agent))
        .map(|agent| AgentOffer {
            id: agent.id().to_owned(),
            name: agent.name().to_owned(),
        })
        .collect()
}

/// The name of the agent with `id`, as a tab shows it.
pub(crate) fn name(id: &str) -> String {
    agent(id).map_or_else(|| id.to_owned(), |agent| agent.name().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installed_agents_are_offered_in_the_menus_order() {
        let shown = installed(&candidates(), |agent| matches!(agent, Agent::Claude | Agent::OpenCode));
        let ids: Vec<_> = shown.iter().map(|offer| offer.id.as_str()).collect();
        assert_eq!(ids, ["claude", "opencode"]);
        assert!(installed(&candidates(), |_| false).is_empty());
    }

    #[test]
    fn the_iphone_finds_an_agent_by_its_id_and_codex_by_its_old_one() {
        assert_eq!(agent("claude"), Some(Agent::Claude));
        assert_eq!(agent("codex"), Some(Agent::Codex));
        assert_eq!(agent(Agent::Codex.id()), Some(Agent::Codex));
        assert!(agent("nobody").is_none());
        assert_eq!(name("claude"), "Claude");
    }
}
