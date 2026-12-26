//! Tokens, the context window and the plan's usage windows.
//!
//! Codex counts as the Responses API does: cached input is part of the input, and reasoning is part of the output.
//! The thread model keeps cache reads apart from input, so they are taken out of it.

use std::time::{Duration, SystemTime};

use ide_agent_core::json::{read, since_epoch};
use ide_agent_core::mapping::{limit_status, rate_limit};
use ide_thread::{RateLimit, TokenReport, Tokens, TurnUsage, Update, UsagePatch};
use serde_json::Value;

use crate::capabilities::Capabilities;
use crate::protocol::{RateLimitSnapshot, RateLimitWindow, TokenUsageBreakdown, TokenUsageNotification};

/// The session's totals as the thread model counts them.
fn totals(breakdown: &TokenUsageBreakdown) -> Tokens {
    let cached = breakdown.cached_input_tokens.unwrap_or_default();
    Tokens {
        input: breakdown.input_tokens.unwrap_or_default().saturating_sub(cached),
        output: breakdown.output_tokens.unwrap_or_default(),
        cache_read: cached,
        cache_write: breakdown.cache_write_input_tokens.unwrap_or_default(),
    }
}

fn report(breakdown: &TokenUsageBreakdown) -> TokenReport {
    TokenReport {
        total: breakdown.total_tokens.unwrap_or_default(),
        input: breakdown.input_tokens.unwrap_or_default(),
        output: breakdown.output_tokens.unwrap_or_default(),
        cache_read: breakdown.cached_input_tokens,
        cache_write: breakdown.cache_write_input_tokens,
        thought: breakdown.reasoning_output_tokens,
    }
}

/// What the mapper counts across notifications.
#[derive(Debug, Default)]
pub(super) struct Tally {
    latest: Option<Tokens>,
    at_turn_start: Option<Tokens>,
    context_used: Option<u64>,
}

impl Tally {
    pub(super) fn context_used(&self) -> Option<u64> {
        self.context_used
    }

    pub(super) fn turn_started(&mut self) {
        self.at_turn_start = Some(self.latest.unwrap_or_default());
    }

    /// `thread/tokenUsage/updated`: `total` holds the thread's totals, `last` the latest request, whose size is what
    /// the context window holds.
    pub(super) fn token_usage(&mut self, params: &Value) -> Vec<Update> {
        let Some(usage) = read::<TokenUsageNotification>(params).token_usage else {
            return Vec::new();
        };
        let total = &usage.total;
        let tokens = totals(total);
        self.latest = Some(tokens);
        self.context_used = usage.last.total_tokens.or(self.context_used);
        vec![Update::Usage(UsagePatch {
            input_tokens: Some(tokens.input),
            output_tokens: Some(tokens.output),
            cache_read_tokens: Some(tokens.cache_read),
            cache_write_tokens: Some(tokens.cache_write),
            reported_tokens: Some(report(total)),
            context_used: self.context_used,
            context_size: usage.model_context_window,
            ..UsagePatch::default()
        })]
    }

    /// The finished turn: what it took, when the totals before it are known.
    pub(super) fn turn_completed(&mut self, duration: Option<Duration>) -> Vec<Update> {
        let before = self.at_turn_start.take();
        let tokens = match (before, self.latest) {
            (Some(before), Some(after)) => Some(Tokens {
                input: after.input.saturating_sub(before.input),
                output: after.output.saturating_sub(before.output),
                cache_read: after.cache_read.saturating_sub(before.cache_read),
                cache_write: after.cache_write.saturating_sub(before.cache_write),
            }),
            _ => None,
        };
        vec![Update::Usage(UsagePatch {
            turn: Some(TurnUsage {
                message: None,
                cost_usd: None,
                tokens,
                duration,
            }),
            ..UsagePatch::default()
        })]
    }
}

/// Whether use counts against the plan, from the account.
pub(crate) fn subscription(caps: &Capabilities) -> Update {
    Update::Usage(UsagePatch {
        subscription: Some(caps.account.as_ref().is_some_and(|a| a.is_subscription())),
        ..UsagePatch::default()
    })
}

/// The thread model's name for a window of `minutes`, as the usage view knows Claude's.
fn window_name(minutes: Option<u64>, fallback: &str) -> String {
    match minutes {
        Some(300) => "five_hour".into(),
        Some(10080) => "seven_day".into(),
        Some(n) => format!("{n}_minutes"),
        None => fallback.into(),
    }
}

/// The windows of `snapshot`; a notice when one is close to or at its limit.
pub(crate) fn snapshot(snapshot: &RateLimitSnapshot, at: SystemTime) -> Vec<Update> {
    // The server says that a limit is reached but not whose, so a full window tells.
    let is_full = |window: &Option<RateLimitWindow>| {
        window
            .as_ref()
            .and_then(|w| w.used_percent)
            .is_some_and(|used| used >= 100)
    };
    let reached =
        snapshot.rate_limit_reached_type.is_some() && !is_full(&snapshot.primary) && !is_full(&snapshot.secondary);
    let mut out = Vec::new();
    for (slot, window) in [("primary", &snapshot.primary), ("secondary", &snapshot.secondary)] {
        let Some(window) = window else {
            continue;
        };
        let used = window.used_percent.map(|p| p as f64 / 100.0);
        let limit = RateLimit {
            window: window_name(window.window_duration_mins, slot),
            status: limit_status(reached && slot == "primary", used),
            utilization: used,
            resets_at: window.resets_at.and_then(|s| since_epoch(Duration::from_secs(s))),
        };
        out.extend(rate_limit(limit, at));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use ide_thread::{EntryKind, LimitStatus, Notice};
    use serde_json::json;

    use super::*;

    fn rate_limits(snapshot: &Value, at: SystemTime) -> Vec<Update> {
        self::snapshot(&read(snapshot), at)
    }

    #[test]
    fn cached_input_is_taken_out_of_the_input_and_a_turn_counts_what_it_added() {
        let mut tally = Tally::default();
        let usage = |input: u64, cached: u64, output: u64| {
            json!({"threadId": "t", "turnId": "u", "tokenUsage": {
                "total": {"inputTokens": input, "cachedInputTokens": cached, "outputTokens": output,
                          "reasoningOutputTokens": 5, "totalTokens": input + output},
                "last": {"inputTokens": 10, "cachedInputTokens": 0, "outputTokens": 2,
                         "reasoningOutputTokens": 0, "totalTokens": 900},
                "modelContextWindow": 272000}})
        };
        tally.token_usage(&usage(100, 40, 10));
        tally.turn_started();
        let [Update::Usage(patch)]: [Update; 1] = tally.token_usage(&usage(300, 140, 30)).try_into().unwrap() else {
            panic!()
        };
        assert_eq!((patch.input_tokens, patch.cache_read_tokens), (Some(160), Some(140)));
        assert_eq!((patch.context_used, patch.context_size), (Some(900), Some(272000)));
        assert_eq!(patch.reported_tokens.unwrap().thought, Some(5));
        let [Update::Usage(patch)]: [Update; 1] = tally.turn_completed(None).try_into().unwrap() else {
            panic!()
        };
        let tokens = patch.turn.unwrap().tokens.unwrap();
        assert_eq!((tokens.input, tokens.cache_read, tokens.output), (100, 100, 20));
    }

    #[test]
    fn windows_are_named_by_their_length_and_a_full_one_is_rejected() {
        let at = UNIX_EPOCH;
        let updates = rate_limits(
            &json!({"primary": {"usedPercent": 85, "windowDurationMins": 300, "resetsAt": 100},
                    "secondary": {"usedPercent": 10, "windowDurationMins": 10080}}),
            at,
        );
        let Update::RateLimit(five) = &updates[0] else {
            panic!("{updates:?}")
        };
        assert_eq!(
            (five.window.as_str(), &five.status),
            ("five_hour", &LimitStatus::Warning)
        );
        assert_eq!(five.resets_at, Some(UNIX_EPOCH + Duration::from_secs(100)));
        assert!(matches!(
            &updates[1],
            Update::Put {
                entry: EntryKind::Notice(Notice::RateLimit(_)),
                ..
            }
        ));
        assert!(matches!(&updates[2], Update::RateLimit(l) if l.window == "seven_day"));
        let full = rate_limits(
            &json!({"primary": {"usedPercent": 20}, "rateLimitReachedType": "rate_limit_reached"}),
            at,
        );
        assert!(matches!(&full[0], Update::RateLimit(l) if l.status == LimitStatus::Rejected && l.window == "primary"));
    }

    #[test]
    fn a_reset_past_what_the_clock_holds_is_left_out() {
        let updates = rate_limits(
            &json!({"primary": {"usedPercent": 85, "resetsAt": u64::MAX}}),
            UNIX_EPOCH,
        );
        assert!(matches!(&updates[0], Update::RateLimit(l) if l.resets_at.is_none()));
    }

    #[test]
    fn a_full_week_does_not_reject_the_five_hours() {
        let updates = rate_limits(
            &json!({"primary": {"usedPercent": 10, "windowDurationMins": 300},
                "secondary": {"usedPercent": 100, "windowDurationMins": 10080},
                "rateLimitReachedType": "rate_limit_reached"}),
            UNIX_EPOCH,
        );
        let status = |window: &str| {
            updates.iter().find_map(|u| match u {
                Update::RateLimit(l) if l.window == window => Some(l.status.clone()),
                _ => None,
            })
        };
        assert_eq!(status("five_hour"), Some(LimitStatus::Allowed));
        assert_eq!(status("seven_day"), Some(LimitStatus::Rejected));
    }
}
