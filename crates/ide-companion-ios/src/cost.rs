//! What a conversation cost, from the usage every `response.done` reports, which OpenAI says matches the bill (R104).

#[cfg(target_os = "ios")]
use objc2_foundation::{NSNumber, NSNumberFormatter, NSNumberFormatterStyle, NSString, NSUserDefaults};
use serde_json::Value;

/// US dollars per million tokens of gpt-realtime-2.1-mini (developers.openai.com/api/docs/pricing).
const TEXT_IN: f64 = 0.60;
const TEXT_CACHED: f64 = 0.06;
const TEXT_OUT: f64 = 2.40;
const AUDIO_IN: f64 = 10.0;
const AUDIO_CACHED: f64 = 0.30;
const AUDIO_OUT: f64 = 20.0;

#[cfg(target_os = "ios")]
const LAST_CENTS: &str = "voice.last-conversation-cents";

/// Tokens of one response or of a whole conversation; the cached ones are part of the input ones.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Usage {
    pub(crate) responses: u64,
    pub(crate) text_in: u64,
    pub(crate) text_cached: u64,
    pub(crate) audio_in: u64,
    pub(crate) audio_cached: u64,
    pub(crate) text_out: u64,
    pub(crate) audio_out: u64,
}

impl Usage {
    /// The usage in a `response.done` event's response.
    pub(crate) fn of(response: &Value) -> Usage {
        let usage = &response["usage"];
        let count = |v: &Value| v.as_u64().unwrap_or(0);
        let input = &usage["input_token_details"];
        let output = &usage["output_token_details"];
        Usage {
            responses: 1,
            text_in: count(&input["text_tokens"]),
            text_cached: count(&input["cached_tokens_details"]["text_tokens"]),
            audio_in: count(&input["audio_tokens"]),
            audio_cached: count(&input["cached_tokens_details"]["audio_tokens"]),
            text_out: count(&output["text_tokens"]),
            audio_out: count(&output["audio_tokens"]),
        }
    }

    pub(crate) fn add(&mut self, other: Usage) {
        self.responses += other.responses;
        self.text_in += other.text_in;
        self.text_cached += other.text_cached;
        self.audio_in += other.audio_in;
        self.audio_cached += other.audio_cached;
        self.text_out += other.text_out;
        self.audio_out += other.audio_out;
    }

    /// The price in US cents.
    pub(crate) fn cents(&self) -> f64 {
        let tokens = |n: u64, price: f64| n as f64 * price;
        let dollars = tokens(self.text_in.saturating_sub(self.text_cached), TEXT_IN)
            + tokens(self.text_cached, TEXT_CACHED)
            + tokens(self.audio_in.saturating_sub(self.audio_cached), AUDIO_IN)
            + tokens(self.audio_cached, AUDIO_CACHED)
            + tokens(self.text_out, TEXT_OUT)
            + tokens(self.audio_out, AUDIO_OUT);
        dollars / 10_000.0
    }

    /// The share of input tokens read from the cache, in percent.
    pub(crate) fn cached_percent(&self) -> u64 {
        let input = self.text_in + self.audio_in;
        if input == 0 {
            return 0;
        }
        (self.text_cached + self.audio_cached) * 100 / input
    }
}

#[cfg(target_os = "ios")]
/// Keeps what the conversation that just ended cost, for the key's form.
pub(crate) fn remember(usage: &Usage) {
    let defaults = NSUserDefaults::standardUserDefaults();
    defaults.setDouble_forKey(usage.cents(), &NSString::from_str(LAST_CENTS));
}

#[cfg(target_os = "ios")]
/// What the last conversation cost in US cents, formatted for the user's language; `None` before the first one.
pub(crate) fn last() -> Option<String> {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str(LAST_CENTS);
    defaults.objectForKey(&key)?;
    let formatter = NSNumberFormatter::new();
    formatter.setNumberStyle(NSNumberFormatterStyle::DecimalStyle);
    formatter.setMinimumFractionDigits(1);
    formatter.setMaximumFractionDigits(1);
    let number = NSNumber::new_f64(defaults.doubleForKey(&key));
    formatter.stringFromNumber(&number).map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_response_costs_its_tokens_at_their_prices() {
        let usage = Usage::of(&json!({"usage": {
            "input_tokens": 3_100,
            "input_token_details": {
                "text_tokens": 2_000,
                "audio_tokens": 1_100,
                "cached_tokens": 2_800,
                "cached_tokens_details": {"text_tokens": 1_900, "audio_tokens": 900},
            },
            "output_tokens": 230,
            "output_token_details": {"text_tokens": 30, "audio_tokens": 200},
        }}));
        assert_eq!(usage.audio_cached, 900);
        // 100 × 0.60 + 1,900 × 0.06 + 200 × 10 + 900 × 0.30 + 30 × 2.40 + 200 × 20 = 6,516 dollars per million.
        assert!((usage.cents() - 0.6516).abs() < 1e-9);
        assert_eq!(usage.cached_percent(), 90);
    }

    #[test]
    fn missing_usage_counts_as_nothing() {
        let usage = Usage::of(&json!({"status": "cancelled"}));
        assert_eq!(usage.cents(), 0.0);
        assert_eq!(usage.cached_percent(), 0);
    }
}
