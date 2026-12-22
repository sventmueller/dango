//! What a later release may say beyond this one (docs/phase-32.md, E486): a protocol and an optional name nobody here
//! knows, a field more in every object, and news of methods that do not exist yet.

use serde_json::{Map, Value, json};

use crate::relay::LATER;

/// Has `message` say what a later release may add to it.
pub(crate) fn grow(message: &mut Value) {
    if let Some(newest) = message["params"]["protocols"]["newest"].as_u64() {
        message["params"]["protocols"]["newest"] = (newest + 1).into();
    }
    for side in ["params", "result"] {
        if let Some(names) = message[side]["capabilities"].as_array_mut() {
            names.push(format!("garden{LATER}").into());
        }
    }
    for told in ["/params", "/result", "/error/data"] {
        if let Some(told) = message.pointer_mut(told) {
            widen(told);
        }
    }
    if let Value::Object(envelope) = message {
        add(envelope);
    }
}

/// The fields whose object lists things by their names, so that a name more is a thing more and no field.
const LISTS: [&str; 2] = ["addons", "lanes"];

/// Puts a field more into `value` and every object inside it. One with a single field may be a variant's name over
/// what it carries, beside which no release puts anything.
fn widen(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields.iter_mut() {
                match value {
                    Value::Object(listed) if LISTS.contains(&name.as_str()) => listed.values_mut().for_each(widen),
                    value => widen(value),
                }
            }
            if fields.len() != 1 {
                add(fields);
            }
        }
        Value::Array(values) => values.iter_mut().for_each(widen),
        _ => {}
    }
}

fn add(fields: &mut Map<String, Value>) {
    fields.insert(format!("songs{LATER}"), json!({"count": 3, "titles": ["one", null]}));
}

/// News of methods no release has yet, of a subject both sides know and of one they do not.
pub(crate) fn news() -> [Value; 2] {
    ["tab/painted", "garden/grown"]
        .map(|method| json!({"jsonrpc": "2.0", "method": format!("{method}{LATER}"), "params": {"plant": 7}}))
}
