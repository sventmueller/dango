//! What a session used up, for the budgets, and its quota windows, each reported only when it changed.

use ide_factory::budget::UsageReport;
use ide_factory::quota::{QuotaKey, QuotaObservation, QuotaStatus};
use ide_factory::routing::Agent;
use ide_factory::services::limited_agent;
use ide_thread::{LimitStatus, Thread};

use super::View;
use crate::session_account::service;
use crate::session_links::Link;

/// The session's usage, when it changed: dollars only where the user pays them, not on a subscription.
pub(super) fn changed_usage(link: &mut Link, thread: &Thread) -> Option<UsageReport> {
    let usage = thread.usage();
    let tokens = usage.input_tokens + usage.output_tokens + usage.cache_read_tokens;
    let report = UsageReport {
        dollars: usage.cost_usd.filter(|_| !usage.subscription),
        tokens: (tokens > 0).then_some(tokens),
        tokens_reliable: matches!(link.agent, Agent::Claude | Agent::Codex | Agent::Own)
            || limited_agent(&link.agent).is_some(),
    };
    if report == UsageReport::default() || link.usage == Some(report) {
        return None;
    }
    link.usage = Some(report);
    Some(report)
}

/// The quota windows the session reported anew.
pub(super) fn changed_limits(link: &mut Link, view: &View<'_>) -> Vec<QuotaObservation> {
    let limits = view.thread.rate_limits();
    if limits == link.limits.as_slice() {
        return Vec::new();
    }
    link.limits = limits.to_vec();
    let service = service(&link.agent, view.thread.usage().subscription);
    let before = link.account.as_ref().map_or(&[][..], |runs| &runs.before);
    limits
        .iter()
        .filter(|limit| !before.contains(limit))
        .map(|limit| QuotaObservation {
            key: QuotaKey {
                account: link.agent.to_string(),
                service: service.clone(),
                window: limit.window.clone(),
            },
            utilization: limit.utilization,
            status: match limit.status {
                LimitStatus::Allowed => QuotaStatus::Allowed,
                LimitStatus::Warning | LimitStatus::Unknown(_) => QuotaStatus::Warning,
                LimitStatus::Rejected => QuotaStatus::Rejected,
            },
            window_seconds: window_seconds(&limit.window),
            resets_at: limit.resets_at.and_then(|at| {
                // A time before 1970 says nothing about when the window ends.
                let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
                u64::try_from(since.as_millis()).ok()
            }),
            observed_at: view.now.wall,
        })
        .collect()
}

/// How long a window of this name lasts; a day for one the name does not tell.
pub(super) fn window_seconds(window: &str) -> u64 {
    let hour = 60 * 60;
    match window {
        w if w.contains("five_hour") || w.contains("5h") => 5 * hour,
        w if w.contains("seven_day") || w.contains("week") => 7 * 24 * hour,
        w if w.contains("hour") => hour,
        _ => 24 * hour,
    }
}
