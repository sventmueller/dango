//! Orders whose agent reads connected services (E617): their agent runs in a closed environment that the server sets up
//! and not the session (E647), so the Leitstand asks its host for the agent's turns and hands over what the order may touch.

use std::path::PathBuf;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_factory::routing::Agent;
use ide_factory::services::{NoServices, OrderServices, ServiceRead, limited_agent};
use ide_factory::{OrderId, Role};
use ide_session::turns::Turns;
use splat_i18n::t;

/// What an order hands to the one who runs its agent in bounds of its own.
pub struct LimitedOrder {
    /// The folder whose project the order belongs to.
    pub root: PathBuf,
    pub order: OrderId,
    pub title: String,
    pub services: OrderServices,
    pub worktree: PathBuf,
    /// Folders besides the worktree the agent may write.
    pub writes: Vec<PathBuf>,
    /// Folders the agent may only read.
    pub reads: Vec<PathBuf>,
    /// The login shell's environment without credentials.
    pub env: Vec<(String, String)>,
    /// Hears each reading of a service as it is done.
    pub heard: Box<dyn Fn(ServiceRead) + Send + Sync>,
}

pub trait LimitedHost {
    /// The turns of the agent `order` names, which reads the order's services and nothing else outside its folders;
    /// refused by a host that cannot keep the agent in bounds.
    fn limited_turns(&self, order: LimitedOrder) -> Result<Arc<dyn Turns>, Explained> {
        drop(order);
        Err(nowhere())
    }
}

/// What a host says that cannot keep an agent in bounds.
pub fn nowhere() -> Explained {
    Explained(t("Aufträge mit verbundenen Diensten laufen nur auf dem Server.").into())
}

/// The turns of an order with services for the `role` that `agent` takes, from what the order itself keeps; `None` for
/// an order without any.
pub(super) fn turns(
    host: &dyn LimitedHost,
    may_read: Option<Result<OrderServices, NoServices>>,
    (role, agent): (Role, &Agent),
    order: impl FnOnce(OrderServices) -> LimitedOrder,
) -> Option<Result<Arc<dyn Turns>, Explained>> {
    let services = match may_read? {
        Ok(services) => services,
        Err(why) => return Some(Err(Explained(crate::model::services::refusal(why).into()))),
    };
    let fits = role == Role::Builder && limited_agent(agent) == Some(services.agent.as_str());
    if !fits {
        return Some(Err(Explained(
            t("Nur der für die verbundenen Dienste gewählte Agent kann diesen Auftrag ausführen.").into(),
        )));
    }
    Some(host.limited_turns(order(services)))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use ide_factory::services::ServiceUse;

    use super::*;

    struct NoServer;

    impl LimitedHost for NoServer {}

    fn services() -> OrderServices {
        OrderServices {
            agent: "claude".into(),
            model: "model-1".into(),
            uses: vec![ServiceUse {
                connection: "c1".into(),
                action: "tickets".into(),
            }],
            agreed: "mark".into(),
        }
    }

    /// Whether the agent is refused, `None` where the order has no services, and whether the host was asked for it.
    fn started(may_read: Option<Result<OrderServices, NoServices>>, role: Role, agent: &Agent) -> (Option<bool>, bool) {
        let asked = Cell::new(false);
        let turns = turns(&NoServer, may_read, (role, agent), |services| {
            asked.set(true);
            LimitedOrder {
                root: "/r".into(),
                order: OrderId("o-1".into()),
                title: String::new(),
                services,
                worktree: "/w".into(),
                writes: Vec::new(),
                reads: Vec::new(),
                env: Vec::new(),
                heard: Box::new(|_| {}),
            }
        });
        (turns.map(|turns| turns.is_err()), asked.get())
    }

    #[test]
    fn only_the_chosen_agent_of_an_order_that_may_read_is_asked_for() {
        let limited = Agent::Acp("limited-claude".into());
        assert_eq!(started(None, Role::Builder, &Agent::Claude), (None, false));
        for (may_read, role, agent) in [
            (Err(NoServices::ForeignText), Role::Builder, &limited),
            (Err(NoServices::NotAgreed), Role::Builder, &limited),
            (Ok(services()), Role::Builder, &Agent::Claude),
            (Ok(services()), Role::Reviewer, &limited),
        ] {
            assert_eq!(started(Some(may_read), role, agent), (Some(true), false));
        }
        let asked = started(Some(Ok(services())), Role::Builder, &limited);
        assert_eq!(asked, (Some(true), true), "a host without bounds refuses");
    }
}
