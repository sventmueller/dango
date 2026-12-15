//! The fields every path reads alike from the JSON an agent writes.

use serde_json::Value;

/// The string field `name` of `value`; `None` when it is missing or no string.
pub fn str_field<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

/// The string field `name` of `value` as a string of its own; `None` when it is missing or no string.
pub fn text(value: &Value, name: &str) -> Option<String> {
    str_field(value, name).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_a_string_field_is_text() {
        let value = json!({"a": "x", "b": 1, "c": null});
        assert_eq!(str_field(&value, "a"), Some("x"));
        assert_eq!(text(&value, "a").as_deref(), Some("x"));
        assert_eq!(text(&value, "b"), None);
        assert_eq!(text(&value, "c"), None);
        assert_eq!(text(&value, "d"), None);
        assert_eq!(text(&json!("a"), "a"), None);
    }
}
