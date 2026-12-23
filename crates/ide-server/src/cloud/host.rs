use crate::agents::Agents;
use crate::ci_hosts::CiHosts;
use crate::clients::Clients;
use crate::factory::Slot;
use crate::restart_gate::Admitted;
use crate::tabs::Tabs;
use crate::terminals::Terminals;
use crate::work::Work;

use super::companion::Companion;

/// What the iPhone's side of the server reaches of the rest of it.
pub(crate) trait Host: Send + Sync + 'static {
    /// What runs in the server.
    fn work(&self) -> &Work;

    fn companion(&self) -> &Companion;

    fn factory(&self) -> &Slot;

    /// The user's CI host rules.
    fn ci_hosts(&self) -> &CiHosts;

    /// The connected clients.
    fn connected(&self) -> &Clients;

    /// Leave to begin work, `None` while a restart is decided.
    fn try_enter(&self) -> Option<Admitted>;

    fn tabs(&self) -> &Tabs {
        self.work().tabs()
    }

    fn terminals(&self) -> &Terminals {
        self.work().terminals()
    }

    fn agents(&self) -> &Agents {
        self.work().agents()
    }
}

/// So a test hands its hub on as it holds it.
#[cfg(test)]
impl Host for std::sync::Arc<crate::Hub> {
    fn work(&self) -> &Work {
        (**self).work()
    }

    fn companion(&self) -> &Companion {
        (**self).companion()
    }

    fn factory(&self) -> &Slot {
        (**self).factory()
    }

    fn ci_hosts(&self) -> &CiHosts {
        (**self).ci_hosts()
    }

    fn connected(&self) -> &Clients {
        (**self).connected()
    }

    fn try_enter(&self) -> Option<Admitted> {
        Host::try_enter(&**self)
    }
}
