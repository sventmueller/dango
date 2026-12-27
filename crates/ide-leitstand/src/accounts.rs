//! Orders that go on with another subscription (E576): a turn the plan of its account refused goes on in the same session
//! with the account that takes over, before the order hears of it, and orders that wait for a quota start once another
//! account took over from the one whose share is used up.

use std::path::{Path, PathBuf};

use ide_factory::quota::{QuotaBook, QuotaObservation, QuotaStatus};
use ide_factory::routing::Agent;
use ide_factory::{Condition, InputKind, PauseReason};
use ide_leitstand_wire::AccountLimit;
use ide_session::accounts::{Harness, OWN};
use ide_session::{Prompt, SessionId, TurnEnd};
use ide_thread::{RateLimit, Thread};
use splat_i18n::{t, tf};

use super::delivery::{BookNews, Delivery, SessionNews};
use super::environment::login;
use super::session_account::{RunsWith, TakesOver, service};
use super::session_links::{Link, Sessions};
use super::{Leitstand, threads};
use crate::{Host, Services};

/// How long orders wait before they ask again for another account, in milliseconds.
const ASK_AGAIN: u64 = 5 * 60 * 1000;

fn agent_of(harness: Harness) -> Agent {
    match harness {
        Harness::Claude => Agent::Claude,
        Harness::Codex => Agent::Codex,
    }
}

/// The limit that refused the turn `end` of `link`, where another account may take over.
pub(super) fn refused(link: &Link, end: &TurnEnd, thread: &Thread) -> Option<RateLimit> {
    let runs = link.account.as_ref()?;
    matches!(end.outcome, ide_session::Outcome::Failed(_))
        .then(|| ide_session::limit::refused_by(thread, &runs.before))
        .flatten()
}

/// Keeps what `observed` says of refused windows from the orders while a turn of `link` runs, as they would leave the
/// agent although another account may take over; what they hear now.
pub(super) fn held_back(link: &mut Link, observed: Vec<QuotaObservation>) -> Vec<QuotaObservation> {
    if link.account.is_none() {
        return observed;
    }
    let (refused, mut told): (Vec<_>, Vec<_>) =
        (observed.into_iter()).partition(|observation| observation.status == QuotaStatus::Rejected);
    link.withheld.extend(refused);
    if link.prompts.is_empty() && link.refused.is_none() {
        told.append(&mut link.withheld);
    }
    told
}

fn seconds(at: std::time::SystemTime) -> Option<u64> {
    let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_secs())
}

/// The account that takes over from the one that reached `limit`, with the environment of an order's session.
fn taking_over(services: &dyn Services, harness: Harness, limit: &AccountLimit) -> Option<TakesOver> {
    let name = services.limit_reached(limit)?;
    let mut env = ide_process::order_env::for_orders(&login(services), &[]);
    let runs = RunsWith::prepare(services, harness, &mut env)
        .inspect_err(|why| ide_core::diag::report("switching the account of an order", &why.0))
        .ok()?;
    Some(TakesOver {
        env,
        account: runs.account,
        name,
    })
}

impl Leitstand {
    /// Asks for another account for session `id`, whose turn was refused; [`Leitstand::switched`] hears the answer.
    pub(super) fn ask_to_switch(&self, id: SessionId) {
        let asked = {
            let sessions = self.sessions.borrow();
            let link = sessions.links.get(&id);
            link.and_then(|link| {
                let (runs, refused) = (link.account.as_ref()?, link.refused.as_ref()?);
                let limit = AccountLimit {
                    agent: runs.harness.id().to_owned(),
                    account: runs.account.clone(),
                    orders_share: false,
                    resets: refused.limit.resets_at.and_then(seconds),
                };
                Some((runs.harness, limit))
            })
        };
        let Some((harness, limit)) = asked else { return };
        let (back, services) = (self.back(), self.bridge.services());
        let answered = back.clone();
        let started = threads::spawn("order-account", move || {
            let next = taking_over(&*services, harness, &limit);
            answered.deliver(Delivery::Session(SessionNews::Switched(id, next.map(Box::new))));
        });
        if let Err(why) = started {
            ide_core::diag::report("switching the account of an order", why);
            back.deliver(Delivery::Session(SessionNews::Switched(id, None)));
        }
    }

    /// Goes on in session `id` with the account that takes over, or tells its order that the turn was refused.
    pub(super) fn switched(&self, cx: &dyn Host, id: SessionId, next: Option<TakesOver>) {
        let gone_on = {
            let mut sessions = self.sessions.borrow_mut();
            sessions.go_on(id, next)
        };
        match gone_on {
            Some(GoneOn::With(agent)) => start_over(self, cx, &agent),
            Some(GoneOn::Not { root, withheld, ended }) => {
                for observation in withheld {
                    self.observe_quota(cx, observation);
                }
                self.input(cx, &root, *ended);
            }
            None => {}
        }
    }
}

/// Forgets what is known of the quota of `agent`, whose sessions run with another account now.
pub(super) fn start_over(leitstand: &Leitstand, cx: &dyn Host, agent: &Agent) {
    let (account, service) = (agent.to_string(), service(agent, true));
    let known: Vec<QuotaObservation> = {
        let shared = leitstand.shared.borrow();
        (shared.quotas.observations())
            .filter(|known| known.key.account == account && known.key.service == service)
            .cloned()
            .collect()
    };
    let observed_at = leitstand.clock.now().wall;
    for known in known {
        let unknown = QuotaObservation {
            utilization: None,
            status: QuotaStatus::Allowed,
            resets_at: None,
            observed_at,
            ..known
        };
        leitstand.observe_quota(cx, unknown);
    }
}

/// Asks for another account where orders of `root` wait for a quota whose share for orders is used up.
pub(super) fn ask_for_share(leitstand: &Leitstand, root: &Path) {
    let now = leitstand.clock.now();
    let share = {
        let folders = leitstand.folders.borrow();
        let Some(folder) = folders.get(root) else { return };
        let waits = |order: &ide_factory::Order| *order.condition() == Condition::Paused(PauseReason::Quota);
        let Some(_) = folder.factory.orders().find(|order| waits(order)) else {
            return;
        };
        folder.factory.rules().limits().window_start_share()
    };
    let used: Vec<(Harness, Option<u64>)> = {
        let mut shared = leitstand.shared.borrow_mut();
        if shared
            .share_asked
            .is_some_and(|at| now.wall < at.saturating_add(ASK_AGAIN))
        {
            return;
        }
        shared.share_asked = Some(now.wall);
        let used_up = |harness: &Harness| {
            let agent = agent_of(*harness);
            let quota = (shared.quotas).state(&agent.to_string(), &service(&agent, true), now.wall);
            !quota.allows_start(share)
        };
        let resets = |harness: Harness| {
            let account = agent_of(harness).to_string();
            let ends = (shared.quotas.observations())
                .filter(|known| known.key.account == account && QuotaBook::current(known, now.wall))
                .filter(|known| known.utilization.is_none_or(|used| used >= share));
            ends.filter_map(|known| known.resets_at).max().map(|at| at / 1000)
        };
        (Harness::ALL.into_iter().filter(used_up))
            .map(|harness| (harness, resets(harness)))
            .collect()
    };
    for (harness, resets) in used {
        let (back, services) = (leitstand.back(), leitstand.bridge.services());
        let started = threads::spawn("order-account", move || {
            let Ok(chosen) = services.agent_account(harness) else {
                return;
            };
            let limit = AccountLimit {
                agent: harness.id().to_owned(),
                account: chosen.map_or_else(|| OWN.to_owned(), |chosen| chosen.account.id.clone()),
                orders_share: true,
                resets,
            };
            if services.limit_reached(&limit).is_some() {
                back.deliver(Delivery::Books(BookNews::StartOver(agent_of(harness))));
            }
        });
        if let Err(why) = started {
            ide_core::diag::report("switching the account of the orders", why);
        }
    }
}

/// What became of a session whose turn was refused.
enum GoneOn {
    /// Its agent runs with another account now.
    With(Agent),
    /// No other account took over; what the order of `root` hears.
    Not {
        root: PathBuf,
        withheld: Vec<QuotaObservation>,
        ended: Box<InputKind>,
    },
}

impl Sessions {
    fn go_on(&mut self, id: SessionId, next: Option<TakesOver>) -> Option<GoneOn> {
        let link = self.links.get_mut(&id)?;
        let refused = link.refused.take()?;
        let driver = self.registry.as_mut().and_then(|registry| registry.get_mut(id));
        let went_on = next.zip(driver).and_then(|(next, driver)| {
            let mut prompt = Prompt::new(t("Mach dort weiter, wo du unterbrochen wurdest."));
            prompt.schema.clone_from(&link.schema);
            let told = tf("Limit erreicht, weiter mit dem Konto „{}“", &[&next.name]);
            let turn = driver.go_on_in(next.env, &told, prompt)?;
            Some((turn, next.account, driver.thread().rate_limits().to_vec()))
        });
        let withheld = std::mem::take(&mut link.withheld);
        let (Some((turn, account, before)), Some(runs)) = (went_on, link.account.as_mut()) else {
            let root = link.root.clone();
            let ended = Box::new(InputKind::Session(link.order.clone(), link.key.clone(), refused.ended));
            return Some(GoneOn::Not { root, withheld, ended });
        };
        link.prompts.extend(refused.prompt.map(|prompt| (turn, prompt)));
        (runs.account, runs.before) = (account, before);
        Some(GoneOn::With(link.agent.clone()))
    }
}

#[cfg(test)]
mod tests;
