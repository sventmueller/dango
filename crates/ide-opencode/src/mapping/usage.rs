//! Tokens, cost and the context window, from `TokenUsage.Info`.
//!
//! OpenCode counts cache reads and writes apart from the input, as the thread model does, and reasoning apart from
//! the output; reasoning is billed as output, so it is added to it. A step's tokens are what one request to the model
//! took, so the latest step's sum is what the context holds.

use std::time::{Duration, SystemTime};

use ide_agent_core::json::{duration_ms, read, since_epoch};
use ide_thread::{EntryKind, LimitStatus, Notice, RateLimit, TokenReport, Tokens, TurnUsage, Update, UsagePatch};
use serde_json::Value;

use super::payload::{Meter, TokenUsage, UsageLimits};
use super::put;

/// From how much of a window used on a limit counts as close.
const WARNING_SHARE: f64 = 0.8;

impl TokenUsage {
    /// The tokens as the thread model counts them.
    pub(crate) fn tokens(&self) -> Tokens {
        Tokens {
            input: self.input,
            output: self.output + self.reasoning,
            cache_read: self.cache.read,
            cache_write: self.cache.write,
        }
    }

    fn report(&self) -> TokenReport {
        let tokens = self.tokens();
        TokenReport {
            total: tokens.total(),
            input: tokens.input,
            output: self.output,
            cache_read: Some(tokens.cache_read),
            cache_write: Some(tokens.cache_write),
            thought: Some(self.reasoning),
        }
    }
}

fn add(a: Tokens, b: Tokens) -> Tokens {
    Tokens {
        input: a.input + b.input,
        output: a.output + b.output,
        cache_read: a.cache_read + b.cache_read,
        cache_write: a.cache_write + b.cache_write,
    }
}

/// What the mapper counts across events.
#[derive(Debug, Default)]
pub(super) struct Tally {
    turn: Option<(Tokens, f64)>,
    context_used: Option<u64>,
}

impl Tally {
    pub(super) fn context_used(&self) -> Option<u64> {
        self.context_used
    }

    pub(super) fn turn_started(&mut self) {
        self.turn = Some((Tokens::default(), 0.0));
    }

    /// `session.step.ended` or a failed step that reports its tokens: one request to the model.
    pub(super) fn step(
        &mut self,
        usage: Option<&TokenUsage>,
        cost: Option<f64>,
        context_size: Option<u64>,
    ) -> Vec<Update> {
        let Some(usage) = usage else {
            return Vec::new();
        };
        let step = usage.tokens();
        let cost = cost.unwrap_or_default();
        if let Some((sum, spent)) = &mut self.turn {
            *sum = add(*sum, step);
            *spent += cost;
        }
        self.context_used = Some(step.total()).filter(|n| *n > 0).or(self.context_used);
        vec![Update::Usage(UsagePatch {
            context_used: self.context_used,
            context_size,
            ..UsagePatch::default()
        })]
    }

    /// `session.usage.updated`: the session's totals.
    pub(super) fn totals(&mut self, usage: Option<&TokenUsage>, cost: Option<f64>) -> Vec<Update> {
        let Some(usage) = usage else {
            return Vec::new();
        };
        let totals = usage.tokens();
        vec![Update::Usage(UsagePatch {
            input_tokens: Some(totals.input),
            output_tokens: Some(totals.output),
            cache_read_tokens: Some(totals.cache_read),
            cache_write_tokens: Some(totals.cache_write),
            cost_usd: cost,
            reported_tokens: Some(usage.report()),
            ..UsagePatch::default()
        })]
    }

    /// The finished turn: what its steps took and cost.
    pub(super) fn turn_completed(&mut self, duration: Option<Duration>) -> Vec<Update> {
        let Some((tokens, cost)) = self.turn.take() else {
            return Vec::new();
        };
        vec![Update::Usage(UsagePatch {
            turn: Some(TurnUsage {
                message: None,
                cost_usd: Some(cost),
                tokens: Some(tokens),
                duration,
            }),
            ..UsagePatch::default()
        })]
    }
}

/// The meters of an OpenCode Go subscription in `UsageLimits.Info`, named by their window; a notice when one is close
/// to or at its limit.
pub(crate) fn rate_limits(info: &Value, at: SystemTime) -> Vec<Update> {
    let mut out = Vec::new();
    let Some(go) = read::<UsageLimits>(info).go else {
        return out;
    };
    let meters: [(&str, &Option<Meter>); 3] = [
        ("rolling", &go.rolling),
        ("weekly", &go.weekly),
        ("monthly", &go.monthly),
    ];
    for (window, meter) in meters {
        let Some(meter) = meter else {
            continue;
        };
        let share = meter.percent.map(|p| p / 100.0);
        let status = match share {
            _ if meter.limited => LimitStatus::Rejected,
            Some(share) if share >= 1.0 => LimitStatus::Rejected,
            Some(share) if share >= WARNING_SHARE => LimitStatus::Warning,
            _ => LimitStatus::Allowed,
        };
        let limit = RateLimit {
            window: window.to_string(),
            status,
            utilization: share,
            resets_at: meter.resets_at.and_then(duration_ms).and_then(since_epoch),
        };
        out.push(Update::RateLimit(limit.clone()));
        if limit.status != LimitStatus::Allowed {
            let key = format!("limit:{window}:{:?}", limit.status);
            out.push(put(key, at, EntryKind::Notice(Notice::RateLimit(limit))));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use serde_json::json;

    use super::super::payload::EventData;
    use super::*;

    fn step_of(tally: &mut Tally, data: Value, context_size: Option<u64>) -> Vec<Update> {
        let data: EventData = read(&data);
        tally.step(data.tokens.as_ref(), data.cost, context_size)
    }

    fn totals_of(tally: &mut Tally, data: Value) -> Vec<Update> {
        let data: EventData = read(&data);
        tally.totals(data.tokens.as_ref(), data.cost)
    }

    #[test]
    fn steps_add_up_to_the_turn_and_the_last_one_fills_the_context() {
        let mut tally = Tally::default();
        tally.turn_started();
        let data = |input: u64, read: u64| {
            json!({"cost": 0.01, "tokens": {"input": input, "output": 10, "reasoning": 5,
                                            "cache": {"read": read, "write": 0}}})
        };
        step_of(&mut tally, data(100, 1000), Some(200000));
        let [Update::Usage(patch)]: [Update; 1] = step_of(&mut tally, data(50, 1200), Some(200000)).try_into().unwrap()
        else {
            panic!()
        };
        assert_eq!((patch.context_used, patch.context_size), (Some(1265), Some(200000)));
        let [Update::Usage(patch)]: [Update; 1] = tally.turn_completed(None).try_into().unwrap() else {
            panic!()
        };
        let turn = patch.turn.unwrap();
        assert_eq!(turn.tokens.unwrap().input, 150);
        assert_eq!(turn.tokens.unwrap().output, 30);
        assert!((turn.cost_usd.unwrap() - 0.02).abs() < 1e-9);
        assert!(tally.turn_completed(None).is_empty(), "a turn ends once");
        let [Update::Usage(totals)]: [Update; 1] = totals_of(
            &mut tally,
            json!({"cost": 1.5, "tokens": {"input": 7, "output": 3, "reasoning": 2, "cache": {"read": 40, "write": 9}}}),
        )
        .try_into()
        .unwrap() else {
            panic!()
        };
        assert_eq!(
            (totals.input_tokens, totals.output_tokens, totals.cache_write_tokens),
            (Some(7), Some(5), Some(9))
        );
        assert_eq!(totals.cost_usd, Some(1.5));
        assert_eq!(totals.reported_tokens.unwrap().thought, Some(2));
    }

    #[test]
    fn go_meters_are_windows_and_a_limited_one_is_rejected() {
        let updates = rate_limits(
            &json!({"workspace": {"id": "w", "usageURL": "u"}, "budgets": [], "go": {
                "rolling": {"percent": 85, "limited": false, "resetsAt": 1000},
                "weekly": {"percent": 10, "limited": false, "resetsAt": 2000},
                "monthly": {"percent": 30, "limited": true, "resetsAt": 3000}}}),
            UNIX_EPOCH,
        );
        let limits: Vec<(String, LimitStatus)> = updates
            .iter()
            .filter_map(|u| match u {
                Update::RateLimit(l) => Some((l.window.clone(), l.status.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            limits,
            [
                ("rolling".to_string(), LimitStatus::Warning),
                ("weekly".to_string(), LimitStatus::Allowed),
                ("monthly".to_string(), LimitStatus::Rejected)
            ]
        );
        assert_eq!(updates.len(), 5, "two notices");
        assert!(rate_limits(&json!({"budgets": []}), UNIX_EPOCH).is_empty());
    }

    #[test]
    fn meters_of_another_shape_are_left_out_or_read_as_allowed() {
        let updates = rate_limits(
            &json!({"go": {"rolling": "full", "weekly": {"percent": "90", "limited": "true", "resetsAt": -5},
                "monthly": {"percent": 100.0}}}),
            UNIX_EPOCH,
        );
        let limits: Vec<_> = updates
            .iter()
            .filter_map(|u| match u {
                Update::RateLimit(l) => Some((l.window.as_str(), l.status.clone(), l.resets_at)),
                _ => None,
            })
            .collect();
        assert_eq!(
            limits,
            [
                ("weekly", LimitStatus::Allowed, None),
                ("monthly", LimitStatus::Rejected, None)
            ]
        );
        assert!(rate_limits(&json!({"go": []}), UNIX_EPOCH).is_empty());
    }

    #[test]
    fn tokens_that_are_there_as_null_still_report() {
        let mut tally = Tally::default();
        assert_eq!(totals_of(&mut tally, json!({"tokens": null})).len(), 1);
        assert!(totals_of(&mut tally, json!({"cost": 1})).is_empty());
        assert_eq!(step_of(&mut tally, json!({"tokens": "x"}), None).len(), 1);
    }
}
