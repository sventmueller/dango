//! Reads out of a passing answer how many tokens the provider says it took.

use ide_core::diag;
use serde_json::Value;

/// The longest event looked into, such as the last one of OpenAI's Responses, which repeats the whole answer.
const LONGEST: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Tokens {
    pub(super) input: u64,
    pub(super) output: u64,
}

/// Listens to one answer.
pub(super) struct Meter {
    /// Whether the answer is a stream of events, one to a line, rather than one JSON text.
    events: bool,
    line: Vec<u8>,
    too_long: bool,
    /// Anthropic counts what it read from and wrote to its cache apart.
    plain: u64,
    cached: u64,
    written: u64,
    output: u64,
}

impl Meter {
    pub(super) fn new(events: bool) -> Meter {
        Meter {
            events,
            line: Vec::new(),
            too_long: false,
            plain: 0,
            cached: 0,
            written: 0,
            output: 0,
        }
    }

    pub(super) fn hear(&mut self, bytes: &[u8]) {
        if !self.events {
            return self.keep(bytes);
        }
        let mut parts = bytes.split(|byte| *byte == b'\n');
        if let Some(first) = parts.next() {
            self.keep(first);
        }
        for part in parts {
            self.read_line();
            self.keep(part);
        }
    }

    fn keep(&mut self, bytes: &[u8]) {
        if self.too_long || self.line.len() + bytes.len() > LONGEST {
            self.too_long = true;
            self.line.clear();
        } else {
            self.line.extend_from_slice(bytes);
        }
    }

    fn read_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        self.too_long = false;
        let json = if self.events {
            line.strip_prefix(b"data:").unwrap_or_default()
        } else {
            &line
        };
        const NAME: &[u8] = b"\"usage\"";
        if !json.windows(NAME.len()).any(|word| word == NAME) {
            return;
        }
        let event = match serde_json::from_slice::<Value>(json) {
            Ok(event) => event,
            Err(error) => {
                // Only the place, as the message could quote the answer.
                diag::report("the count of a model's answer", format!("at byte {}", error.column()));
                return;
            }
        };
        let holders = [Some(&event), event.get("message"), event.get("response")];
        for usage in holders.into_iter().flatten().filter_map(|holder| holder.get("usage")) {
            let count = |names: [&str; 2]| {
                let counts = names.iter().filter_map(|name| usage.get(*name)?.as_u64());
                counts.max().unwrap_or_default()
            };
            // Every count is that of the answer so far.
            self.plain = self.plain.max(count(["input_tokens", "prompt_tokens"]));
            self.cached = self.cached.max(count(["cache_read_input_tokens"; 2]));
            self.written = self.written.max(count(["cache_creation_input_tokens"; 2]));
            self.output = self.output.max(count(["output_tokens", "completion_tokens"]));
        }
    }

    /// What the answer took as far as it came; none where the provider did not say.
    pub(super) fn total(mut self) -> Option<Tokens> {
        self.read_line();
        let input = self.plain.saturating_add(self.cached).saturating_add(self.written);
        let tokens = Tokens {
            input,
            output: self.output,
        };
        (tokens != Tokens::default()).then_some(tokens)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(events: bool, answer: &str, step: usize) -> Option<Tokens> {
        let mut meter = Meter::new(events);
        answer.as_bytes().chunks(step).for_each(|part| meter.hear(part));
        meter.total()
    }

    #[test]
    fn every_protocol_tells_its_tokens_however_the_answer_is_cut() {
        let anthropic = concat!(
            "event: message_start\r\ndata: {\"message\":{\"usage\":{\"input_tokens\":3,\"cache_read_input_tokens\":10,",
            "\"cache_creation_input_tokens\":5,\"output_tokens\":1}}}\r\n\r\n",
            "data: {\"usage\":{\"output_tokens\":4}}\n\ndata: {\"usage\":{\"output_tokens\":7}}\n\n",
        );
        let responses = "data: {\"response\":{\"usage\":{\"input_tokens\":8,\"output_tokens\":2}}}\n\n";
        let chat = "data: {\"usage\":null}\n\ndata: {\"usage\":{\"prompt_tokens\":6,\"completion_tokens\":9}}\n\ndata: [DONE]\n\n";
        let whole = "{\n  \"usage\": {\n \"prompt_tokens\": 6, \"completion_tokens\": 9}\n}";
        for (events, answer, input, output) in [
            (true, anthropic, 18, 7),
            (true, responses, 8, 2),
            (true, chat, 6, 9),
            (false, whole, 6, 9),
        ] {
            for step in [1, 7, 10_000] {
                assert_eq!(heard(events, answer, step), Some(Tokens { input, output }), "{answer}");
            }
        }
    }

    #[test]
    fn an_answer_without_a_count_or_with_nonsense_counts_nothing() {
        for answer in [
            "",
            "data: {\"usage\":",
            "data: {\"usage\":[1]}\n",
            "data: {\"usage\":{\"input_tokens\":-3}}\n",
            "data: [{\"usage\":{}}]\n",
        ] {
            assert_eq!(heard(true, answer, 5), None, "{answer}");
        }
        let mut meter = Meter::new(true);
        meter.hear(&vec![b'x'; LONGEST + 1]);
        meter.hear(b"\ndata: {\"usage\":{\"output_tokens\":2}}\n");
        assert_eq!(meter.total(), Some(Tokens { input: 0, output: 2 }));
    }
}
