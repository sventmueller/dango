//! The entries in the answer of an action that lists something.

use serde_json::Value;

use super::{Failure, Outcome, Part};
use crate::news::{Entry, News, Trigger};

/// The entries of `answer`: those of its list, or all of it as one.
pub fn listed(answer: &str) -> Result<Vec<Value>, Failure> {
    let answer = serde_json::from_str::<Value>(answer);
    let answer = answer.map_err(|error| Failure::Malformed(format!("the service answered without JSON: {error}")))?;
    let items = match answer {
        Value::Array(items) => Some(items),
        Value::Object(fields) => {
            let mut lists = fields.into_iter().filter_map(|(_, value)| match value {
                Value::Array(items) => Some(items),
                _ => None,
            });
            lists.next().filter(|_| lists.next().is_none())
        }
        _ => None,
    };
    items.ok_or_else(|| Failure::Malformed("the service answered without a list".to_owned()))
}

/// What `outcome` lists, told apart as `trigger` says. An entry without an id is an error, as it would be lost.
pub(super) fn all(outcome: &Outcome, trigger: &Trigger) -> Result<News, Failure> {
    let texts = outcome.parts.iter().filter_map(|part| match part {
        Part::Text(text) => Some(text.as_str()),
        Part::Picture { .. } => None,
    });
    let answer = texts.collect::<Vec<_>>().join("\n");
    if outcome.failed {
        return Err(Failure::Refused(answer));
    }
    let items = listed(&answer)?;
    let entry = |item: Value| {
        let id = match item.get(&trigger.id) {
            Some(Value::String(id)) if !id.is_empty() => id.clone(),
            Some(Value::Number(id)) => id.to_string(),
            _ => return Err(Failure::Malformed("an entry of the service has no id".to_owned())),
        };
        Ok(Entry {
            id,
            text: item.to_string(),
        })
    };
    items
        .into_iter()
        .map(entry)
        .collect::<Result<_, Failure>>()
        .map(News::All)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_needs_an_id() {
        let trigger = Trigger {
            id: "id".into(),
            gaps: false,
        };
        let of = |text: &str| {
            let outcome = Outcome {
                parts: vec![Part::Text(text.into())],
                failed: false,
            };
            all(&outcome, &trigger)
        };
        let Ok(News::All(entries)) = of(r#"{"total": 2, "items": [{"id": 7, "a": "x"}, {"id": "b"}]}"#) else {
            panic!("a list");
        };
        assert_eq!(entries.iter().map(|entry| &*entry.id).collect::<Vec<_>>(), ["7", "b"]);
        for wrong in [r#"[{"id": 7}, {"a": 1}]"#, "words", r#"{"a": [], "b": []}"#] {
            assert!(matches!(of(wrong), Err(Failure::Malformed(_))), "{wrong}");
        }
    }
}
