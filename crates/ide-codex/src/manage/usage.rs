//! The account's token usage, as `account/usage/read` answers it.

use serde::Deserialize;

/// The account's token usage.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// The totals.
    pub summary: UsageSummary,
    /// The tokens per day.
    #[serde(default, rename = "dailyUsageBuckets", deserialize_with = "or_empty")]
    pub daily: Vec<DailyUsage>,
}

fn or_empty<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<DailyUsage>, D::Error> {
    Ok(Option::<Vec<DailyUsage>>::deserialize(deserializer)?.unwrap_or_default())
}

/// The totals of the account's token usage; what Codex does not know is `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    /// All tokens.
    #[serde(default)]
    pub lifetime_tokens: Option<u64>,
    /// The most tokens of one day.
    #[serde(default)]
    pub peak_daily_tokens: Option<u64>,
    /// The longest turn, in seconds.
    #[serde(default)]
    pub longest_running_turn_sec: Option<u64>,
    /// The days in a row up to today.
    #[serde(default)]
    pub current_streak_days: Option<u64>,
    /// The most days in a row.
    #[serde(default)]
    pub longest_streak_days: Option<u64>,
}

/// The tokens of one day.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyUsage {
    /// The day, as `YYYY-MM-DD`.
    pub start_date: String,
    /// Its tokens.
    pub tokens: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn usage_without_daily_buckets_reads_as_empty() {
        let usage: Usage =
            crate::session::typed(json!({"summary": {"lifetimeTokens": 9}, "dailyUsageBuckets": null})).unwrap();
        assert_eq!(usage.summary.lifetime_tokens, Some(9));
        assert!(usage.daily.is_empty());
    }
}
