//! Which agents a limited session can take (docs/phase-42.md, E652), with the models they speak to, and why one is not
//! there to start.

use ide_connectors::wire::LimitedAgent;

use super::agents::{Agent, NotDone, SignIn};
use crate::hub::Hub;

const AGENTS: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::OpenCode];

/// Every agent; one that is still to be loaded is offered, as choosing it is what loads it.
pub(crate) fn agents(hub: &Hub) -> Vec<LimitedAgent> {
    let models = hub.connectors().models.get();
    let ids: Vec<String> = models.map_or_else(Vec::new, |models| {
        models.listed().into_iter().map(|model| model.endpoint.id).collect()
    });
    let fits = |agent: Agent, id: &String| {
        let access = models.and_then(|models| models.access(id).ok());
        let dialect = access.map(|access| agent.dialect(&SignIn::Model(access)));
        match dialect {
            Some(Ok(_)) => true,
            None | Some(Err(NotDone::Service { .. } | NotDone::Subscription)) => false,
            Some(Err(why)) => {
                ide_core::diag::report("whether an agent fits a model", why);
                false
            }
        }
    };
    let offered = AGENTS.map(|agent| LimitedAgent {
        id: agent.command().to_owned(),
        name: agent.name().to_owned(),
        refused: (hub.connectors().agents.offers(agent)).err().map(|why| why.to_string()),
        models: ids.iter().filter(|id| fits(agent, id)).cloned().collect(),
    });
    offered.into()
}
