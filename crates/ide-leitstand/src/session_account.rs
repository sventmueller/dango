//! The account the agent of an order's session runs with, what is kept of a turn its plan refused, and what the next
//! agent starts with where another account takes over (E576).

use ide_core::explain::Explained;
use ide_factory::routing::Agent;
use ide_factory::{PromptId, SessionEvent};
use ide_session::accounts::{Harness, OWN};
use ide_thread::RateLimit;

use crate::Services;

/// The account a session runs with.
pub(super) struct RunsWith {
    pub(super) harness: Harness,
    pub(super) account: String,
    /// The limits the thread already showed when the account took the session over, which are those of another.
    pub(super) before: Vec<RateLimit>,
}

/// A turn the plan of its account refused, which its order has not heard of yet.
pub(super) struct Refused {
    pub(super) prompt: Option<PromptId>,
    /// What the order hears where no other account takes over.
    pub(super) ended: SessionEvent,
    pub(super) limit: RateLimit,
}

/// What the next agent of a session starts with.
pub(super) struct TakesOver {
    pub(super) env: Vec<(String, String)>,
    pub(super) account: String,
    pub(super) name: String,
}

impl Refused {
    pub(super) fn new(prompt: Option<PromptId>, ended: SessionEvent, limit: RateLimit) -> Refused {
        Refused { prompt, ended, limit }
    }
}

impl RunsWith {
    /// The account of `harness` a session starts with, `env` readied for it.
    pub(super) fn prepare(
        services: &dyn Services,
        harness: Harness,
        env: &mut Vec<(String, String)>,
    ) -> Result<RunsWith, Explained> {
        let chosen = services.agent_account(harness)?;
        if let Some(chosen) = &chosen {
            chosen.prepare(env).map_err(|error| Explained::of(&error))?;
        }
        Ok(RunsWith {
            harness,
            account: chosen.map_or_else(|| OWN.to_owned(), |chosen| chosen.account.id.clone()),
            before: Vec::new(),
        })
    }
}

/// The billing service of a session's agent, by whether it runs on a subscription.
pub(super) fn service(agent: &Agent, subscription: bool) -> String {
    format!("{agent}-{}", if subscription { "subscription" } else { "api" })
}
