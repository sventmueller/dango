//! What stands in the headers: values and arguments a request mirrors there, and a service's wish for a sign-in.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

/// What a service says in `WWW-Authenticate` when it wants a sign-in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Challenge {
    /// Where the service describes who signs users in for it.
    pub metadata: Option<String>,
    pub scope: Option<String>,
    pub error: Option<String>,
}

impl Challenge {
    /// Reads the header's `Bearer` challenge.
    pub fn read(header: &str) -> Challenge {
        let value = |name: &str| {
            let (mut rest, mut found) = (header, None);
            while let Some((before, after)) = rest.split_once('=') {
                let key = before
                    .rsplit([' ', ','])
                    .find(|part| !part.is_empty())
                    .unwrap_or_default();
                let (value, next) = match after.strip_prefix('"') {
                    Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
                    None => after.split_once(',').unwrap_or((after, "")),
                };
                if key.eq_ignore_ascii_case(name) {
                    found = Some(value.trim().to_owned());
                    break;
                }
                rest = next;
            }
            found
        };
        Challenge {
            metadata: value("resource_metadata"),
            scope: value("scope"),
            error: value("error"),
        }
    }
}

/// Whether `code` is an error only a server of the present generation gives: a header that does not match, a missing
/// capability or a version it does not speak.
pub(super) fn is_modern(code: i64) -> bool {
    (-32022..=-32020).contains(&code)
}

/// `text` as a header carries it: as it is, or encoded where a header could not.
pub(super) fn value(text: &str) -> String {
    let plain = text.bytes().all(|byte| (0x20..0x7f).contains(&byte)) && text.trim() == text;
    let looks_encoded = text.starts_with("=?base64?") && text.ends_with("?=");
    if plain && !looks_encoded {
        text.to_owned()
    } else {
        format!("=?base64?{}?=", STANDARD.encode(text))
    }
}

/// The headers `arguments` are mirrored into, as `schema` marks them with `x-mcp-header`; none where the marks break
/// the protocol's rules.
pub(super) fn of_arguments(schema: &Value, arguments: &Value) -> Option<Vec<(String, String)>> {
    let mut marks = Vec::new();
    reachable(schema, &mut Vec::new(), &mut marks)?;
    if marks.len() != count(schema) {
        return None;
    }
    let mut names: Vec<String> = marks.iter().map(|(name, _)| name.to_ascii_lowercase()).collect();
    names.sort();
    names.dedup();
    if names.len() != marks.len() {
        return None;
    }
    let sent = (marks.into_iter()).filter_map(|(name, path)| {
        let found = path.iter().try_fold(arguments, |value, key| value.get(key))?;
        let text = match found {
            Value::String(text) => text.clone(),
            Value::Bool(flag) => flag.to_string(),
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        Some((format!("Mcp-Param-{name}"), value(&text)))
    });
    Some(sent.collect())
}

type Mark = (String, Vec<String>);

/// Collects the marks a chain of `properties` alone leads to; none for one that is not allowed.
fn reachable(schema: &Value, path: &mut Vec<String>, marks: &mut Vec<Mark>) -> Option<()> {
    if let Some(mark) = schema.get("x-mcp-header") {
        let name = mark.as_str().filter(|name| is_token(name) && !path.is_empty())?;
        let kind = schema.get("type").and_then(Value::as_str);
        if !matches!(kind, Some("string" | "integer" | "boolean")) {
            return None;
        }
        marks.push((name.to_owned(), path.clone()));
    }
    for (key, inner) in schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        path.push(key.clone());
        reachable(inner, path, marks)?;
        path.pop();
    }
    Some(())
}

/// How many marks `schema` holds anywhere; a property that merely has the mark's name is none.
fn count(schema: &Value) -> usize {
    match schema {
        Value::Object(fields) => (fields.iter())
            .map(|(key, inner)| match (key.as_str(), inner) {
                ("x-mcp-header", _) => 1,
                ("properties" | "$defs" | "definitions" | "patternProperties", Value::Object(named)) => {
                    named.values().map(count).sum()
                }
                ("default" | "const" | "enum" | "examples", _) => 0,
                (_, inner) => count(inner),
            })
            .sum(),
        Value::Array(items) => items.iter().map(count).sum(),
        _ => 0,
    }
}

fn is_token(name: &str) -> bool {
    let is_part = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
    !name.is_empty() && name.bytes().all(is_part)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn values_are_encoded_as_the_protocol_shows() {
        for (text, sent) in [
            ("us-west1", "us-west1"),
            ("Hello, 世界", "=?base64?SGVsbG8sIOS4lueVjA==?="),
            (" padded ", "=?base64?IHBhZGRlZCA=?="),
            ("line1\nline2", "=?base64?bGluZTEKbGluZTI=?="),
            ("=?base64?literal?=", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ] {
            assert_eq!(value(text), sent);
        }
    }

    #[test]
    fn marked_arguments_go_into_headers_and_wrong_marks_are_told() {
        let schema = json!({"type": "object", "properties": {
            "region": {"type": "string", "x-mcp-header": "Region"},
            "at": {"type": "object", "properties": {"line": {"type": "integer", "x-mcp-header": "Line"}}},
        }});
        let sent = of_arguments(&schema, &json!({"region": "eu", "at": {"line": 4}})).unwrap();
        let mut sent: Vec<_> = sent
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        sent.sort_unstable();
        assert_eq!(sent, [("Mcp-Param-Line", "4"), ("Mcp-Param-Region", "eu")]);
        assert_eq!(of_arguments(&schema, &json!({"region": null})), Some(Vec::new()));

        let marked = |inner: Value| json!({"type": "object", "properties": inner});
        for wrong in [
            marked(json!({"a": {"type": "number", "x-mcp-header": "A"}})),
            marked(json!({"a": {"type": "string", "x-mcp-header": "a b"}})),
            marked(json!({"a": {"type": "array", "items": {"type": "string", "x-mcp-header": "A"}}})),
            marked(json!({"a": {"type": "string", "x-mcp-header": "A"}, "b": {"type": "string", "x-mcp-header": "a"}})),
        ] {
            assert_eq!(of_arguments(&wrong, &Value::Null), None, "{wrong}");
        }
        let named_so = marked(json!({"x-mcp-header": {"type": "string"}}));
        assert_eq!(of_arguments(&named_so, &Value::Null), Some(Vec::new()));
    }

    #[test]
    fn a_challenge_is_read_whatever_its_order() {
        let read = Challenge::read(
            r#"Bearer error="insufficient_scope", scope="a:read b", resource_metadata="https://x.example/.well-known/y?z=1""#,
        );
        assert_eq!(read.error.as_deref(), Some("insufficient_scope"));
        assert_eq!(read.scope.as_deref(), Some("a:read b"));
        assert_eq!(read.metadata.as_deref(), Some("https://x.example/.well-known/y?z=1"));
        assert_eq!(Challenge::read("Bearer"), Challenge::default());
        assert_eq!(
            Challenge::read("Bearer scope=read, error=x").scope.as_deref(),
            Some("read")
        );
    }
}
