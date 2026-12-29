//! The registry of the orders' sessions and what links each of them to its order (E165).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_factory::budget::UsageReport;
use ide_factory::ids::{ResumeId, StartId};
use ide_factory::quota::QuotaObservation;
use ide_factory::routing::Agent;
use ide_factory::{OrderId, PromptId, SessionKey};
use ide_session::{Driver, Registry, SessionId, SubscriberId, TurnId};

use super::pace::Pace;
use super::session_account::{Refused, RunsWith};

/// What links a session of the registry to its order.
pub(super) struct Link {
    pub(super) root: PathBuf,
    pub(super) order: OrderId,
    pub(super) title: String,
    pub(super) key: SessionKey,
    pub(super) role: ide_factory::Role,
    /// The start it answers; none for a session no factory asked for.
    pub(super) start: Option<StartId>,
    pub(super) agent: Agent,
    pub(super) subscriber: SubscriberId,
    /// The factory's prompt of each turn the driver took.
    pub(super) prompts: BTreeMap<TurnId, PromptId>,
    /// The requests left to the user, by the agent's id.
    pub(super) requests: BTreeMap<String, ide_session::RequestKind>,
    pub(super) started: bool,
    pub(super) resume: Option<ResumeId>,
    pub(super) activity: Option<Activity>,
    pub(super) usage: Option<UsageReport>,
    pub(super) limits: Vec<ide_thread::RateLimit>,
    /// The account it runs with, for an agent whose accounts can be switched.
    pub(super) account: Option<RunsWith>,
    /// The turn the plan of that account refused, while another account is looked for.
    pub(super) refused: Option<Refused>,
    /// The windows that refuse requests, which the order hears of at the end of the turn.
    pub(super) withheld: Vec<QuotaObservation>,
    /// The schema of the last prompt's answer.
    pub(super) schema: Option<serde_json::Value>,
    /// The last steps of its main timeline, for the order's tab.
    pub(super) now: Vec<crate::model::detail::NowStep>,
}

/// What a session shows for the stall rule, compared so only a change goes to the factory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Activity {
    pub(super) running: bool,
    pub(super) tool_since: Option<u64>,
    pub(super) subagents: u32,
    pub(super) background: u32,
    pub(super) queued: u32,
}

/// The registry and what links its sessions to orders.
#[derive(Default)]
pub(super) struct Sessions {
    pub(super) registry: Option<Registry>,
    /// After which number the registry numbers its sessions.
    pub(super) numbered: u64,
    pub(super) links: BTreeMap<SessionId, Link>,
    pub(super) pace: Arc<Pace>,
}

impl Sessions {
    pub(super) fn find(&self, key: &SessionKey) -> Option<SessionId> {
        self.links.iter().find(|(_, link)| link.key == *key).map(|(id, _)| *id)
    }

    /// The order whose builder the session of `key` is.
    pub(super) fn building(&self, key: &SessionKey) -> Option<OrderId> {
        let link = self.links.get(&self.find(key)?)?;
        (link.role == ide_factory::Role::Builder).then(|| link.order.clone())
    }

    /// The links of the sessions that work now, oldest first.
    pub(super) fn working(&self) -> Vec<&Link> {
        let Some(registry) = &self.registry else {
            return Vec::new();
        };
        registry.working().iter().filter_map(|id| self.links.get(id)).collect()
    }

    /// The links of the open sessions of `agent`, whether they work or wait.
    pub(super) fn open_with(&self, agent: &Agent) -> impl Iterator<Item = &Link> {
        self.links.values().filter(move |link| link.agent == *agent)
    }

    /// Whether a session of an order works in `folder` or below it; the AI tabs answer for their own sessions.
    pub(super) fn works_in(&self, folder: &Path) -> bool {
        (self.registry.as_ref()).is_some_and(|r| r.working_in(folder).iter().any(|id| self.links.contains_key(id)))
    }

    /// The session of `key` with its driver, to stop its turn from the activity view.
    pub(super) fn driver(&mut self, key: &SessionKey) -> Option<&mut Driver> {
        let id = self.find(key)?;
        self.registry.as_mut()?.get_mut(id)
    }

    /// Every order's session ends, as the app quits; the AI tabs end their own sessions as they close.
    pub(super) fn stop_all(&mut self) {
        let Some(registry) = self.registry.as_mut() else { return };
        for id in self.links.keys() {
            if let Some(driver) = registry.get_mut(*id) {
                driver.stop();
            }
        }
    }

    /// Ends session `id`, which no order waits for, and lets it go; its order never hears of it.
    pub(super) fn end_unwanted(&mut self, id: SessionId) {
        let sessions = self;
        sessions.links.remove(&id);
        if let Some(registry) = sessions.registry.as_mut() {
            registry.remove(id);
        }
    }

    pub(super) fn stop_session(&mut self, key: &SessionKey, stop: Stop) {
        let sessions = self;
        let Some(id) = sessions.find(key) else { return };
        match stop {
            Stop::Turn => {
                if let Some(driver) = sessions.registry.as_mut().and_then(|r| r.get_mut(id)) {
                    driver.ask_to_stop();
                }
            }
            Stop::Background => {
                if let Some(driver) = sessions.registry.as_mut().and_then(|r| r.get_mut(id)) {
                    driver.stop_background();
                }
            }
            Stop::Session => {
                sessions.links.remove(&id);
                if let Some(registry) = sessions.registry.as_mut() {
                    registry.remove(id);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    Turn,
    Background,
    Session,
}
