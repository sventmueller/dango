//! What the thread and its turns used, as the totals tell it.

use std::time::Duration;

use ide_thread::{ModelCost, Tokens, TurnUsage as ThreadTurn, UsagePatch};

use super::State;
use crate::chat::TurnUsage;
use crate::prices::{Price, PriceTable};
use crate::store::Totals;

/// What a turn took: the difference of the totals after it and before it.
pub(super) fn turn_usage(before: Totals, after: Totals, duration: Duration) -> ThreadTurn {
    let spent = before.input + before.output + before.cache_read + before.cache_write > 0;
    ThreadTurn {
        message: None,
        cost_usd: match (before.cost_usd, after.cost_usd) {
            (Some(before), Some(after)) => Some((after - before).max(0.0)),
            (None, Some(after)) if !spent => Some(after),
            _ => None,
        },
        tokens: Some(Tokens {
            input: after.input.saturating_sub(before.input),
            output: after.output.saturating_sub(before.output),
            cache_read: after.cache_read.saturating_sub(before.cache_read),
            cache_write: after.cache_write.saturating_sub(before.cache_write),
        }),
        duration: Some(duration),
    }
}

/// The model a request went to, which the user may change before its tokens are counted.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Served {
    model: String,
    listed: Option<Price>,
}

impl Served {
    /// The model `state` has chosen now.
    pub(crate) fn by(state: &State) -> Served {
        Served {
            model: state.model.clone(),
            listed: state.listed_price,
        }
    }

    /// The model the provider handed the request to, whose price its list did not come with.
    pub(crate) fn fallback(model: &str) -> Served {
        Served {
            model: model.to_string(),
            listed: None,
        }
    }
}

/// Adds what a request to `served` used to the thread's totals and that model's.
pub(crate) fn count(state: &mut State, prices: &PriceTable, served: &Served, usage: &TurnUsage) {
    let price = prices.price(state.provider.endpoint().kind, &served.model, served.listed);
    let cost = crate::prices::cost(usage, price.as_ref());
    add(&mut state.totals, usage, cost);
    add(state.by_model.entry(served.model.clone()).or_default(), usage, cost);
}

fn add(totals: &mut Totals, usage: &TurnUsage, cost: Option<f64>) {
    let first = totals.input + totals.output + totals.cache_read + totals.cache_write == 0;
    // A cost is shown only while every request had a price; a sum that leaves some out would read as complete.
    totals.cost_usd = match (totals.cost_usd, cost) {
        (Some(sum), Some(cost)) => Some(sum + cost),
        (None, Some(cost)) if first => Some(cost),
        _ => None,
    };
    totals.input += usage.input;
    totals.output += usage.output;
    totals.cache_read += usage.cache_read;
    totals.cache_write += usage.cache_write;
}

/// The thread's usage as the totals have it; by model only while every model's cost is known.
pub(crate) fn usage(state: &State) -> UsagePatch {
    let totals = state.totals;
    let mut models: Option<Vec<ModelCost>> = state
        .by_model
        .iter()
        .map(|(model, totals)| {
            Some(ModelCost {
                model: model.clone(),
                cost_usd: totals.cost_usd?,
                tokens: Tokens {
                    input: totals.input,
                    output: totals.output,
                    cache_read: totals.cache_read,
                    cache_write: totals.cache_write,
                },
                context_window: state.context_size.filter(|_| *model == state.model),
            })
        })
        .collect();
    if let Some(models) = &mut models {
        models.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd));
    }
    UsagePatch {
        input_tokens: Some(totals.input + totals.cache_read + totals.cache_write),
        output_tokens: Some(totals.output),
        cache_read_tokens: Some(totals.cache_read),
        cache_write_tokens: Some(totals.cache_write),
        cost_usd: totals.cost_usd,
        context_used: None,
        context_size: state.context_size,
        models: models.filter(|m| !m.is_empty()),
        ..UsagePatch::default()
    }
}
