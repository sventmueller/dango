//! Reading the JSON an agent writes: typed and lenient, so a field of another type than expected reads as missing,
//! which is reported, and an unknown one is skipped; and the fields every path reads alike.
//!
//! A typed payload derives `Deserialize` and marks each field `#[serde(default, deserialize_with = "lenient")]`, or
//! `"object"` for a nested object, and is read with [`read`].

use std::marker::PhantomData;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::{DeserializeOwned, Deserializer};
use serde::{Deserialize, de};
use serde_json::Value;

/// The string field `name` of `value`; `None` when it is missing or no string.
pub fn str_field<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

/// The string field `name` of `value` as a string of its own; `None` when it is missing or no string.
pub fn text(value: &Value, name: &str) -> Option<String> {
    str_field(value, name).map(str::to_string)
}

/// The payload `value` holds; the default when it is no object.
pub fn read<T: DeserializeOwned + Default>(value: &Value) -> T {
    if value.is_object() {
        T::deserialize(value).unwrap_or_else(|error| {
            ide_core::diag::report(&format!("reading an agent's {}", std::any::type_name::<T>()), error);
            T::default()
        })
    } else {
        T::default()
    }
}

/// What `value` holds as `T`; `None` when it has another type, which is reported unless it is `null`, as agents write
/// that for a field without a value.
fn typed<T: DeserializeOwned>(value: &Value) -> Option<T> {
    match T::deserialize(value) {
        Ok(read) => Some(read),
        Err(_) if value.is_null() => None,
        // The error itself quotes the value, which may be the user's text.
        Err(_) => {
            ide_core::diag::report(
                &format!("reading an agent's field as {}", std::any::type_name::<T>()),
                format_args!("it is {}", kind(value)),
            );
            None
        }
    }
}

/// What JSON calls the type of `value`.
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

/// A field read as `T`, or `T`'s default when it has another type, as `#[serde(default, deserialize_with =
/// "lenient")]`.
pub fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(deserializer: D) -> Result<T, D::Error> {
    Ok(typed(&Value::deserialize(deserializer)?).unwrap_or_default())
}

/// A field holding an object read as `T`, or `T`'s default when it holds anything else, as `#[serde(default,
/// deserialize_with = "object")]`; for a nested struct or an `Option` of one.
pub fn object<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(deserializer: D) -> Result<T, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(read(&value))
}

/// A field that counts once it is there, even as `null`: `Some` of the object it holds, or of `T`'s default when it
/// holds anything else, as `#[serde(default, deserialize_with = "present")]`.
pub fn present<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(Some(read(&value)))
}

/// A field that counts when it is there and not `null`: `Some` of the object it holds, or of `T`'s default when it
/// holds anything else, as `#[serde(default, deserialize_with = "non_null")]`.
pub fn non_null<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok((!value.is_null()).then(|| read(&value)))
}

/// A field that counts once it is there, even as `null`: `Some` of what it holds read as `T`, or of `T`'s default
/// when it has another type, as `#[serde(default, deserialize_with = "there")]`; for a field that is no object.
pub fn there<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(deserializer: D) -> Result<Option<T>, D::Error> {
    Ok(Some(typed(&Value::deserialize(deserializer)?).unwrap_or_default()))
}

/// A field kept as it came, `null` included, so `Some` tells that it is there, as `#[serde(default, deserialize_with =
/// "raw")]`; for data the schema leaves open or that is passed on as it came.
pub fn raw<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

/// An array of objects; an element of another type reads as `T`'s default, and anything but an array is no list,
/// which `lenient` turns into an empty one or, for an `Option<List<T>>`, `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct List<T>(pub Vec<T>);

impl<T> Default for List<T> {
    fn default() -> Self {
        List(Vec::new())
    }
}

impl<'de, T: DeserializeOwned + Default> Deserialize<'de> for List<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Elements<T>(PhantomData<T>);
        impl<'de, T: DeserializeOwned + Default> de::Visitor<'de> for Elements<T> {
            type Value = List<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an array")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<List<T>, A::Error> {
                let mut out = Vec::new();
                while let Some(value) = seq.next_element::<Value>()? {
                    out.push(read(&value));
                }
                Ok(List(out))
            }
        }
        deserializer.deserialize_seq(Elements(PhantomData))
    }
}

impl<T> std::ops::Deref for List<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

/// An array whose elements of another type than `T` read as `None` in their places; anything but an array is no
/// list, which `lenient` turns into an empty one.
#[derive(Debug, Clone, PartialEq)]
pub struct Each<T>(pub Vec<Option<T>>);

impl<T> Default for Each<T> {
    fn default() -> Self {
        Each(Vec::new())
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Each<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let values = Vec::<Value>::deserialize(deserializer)?;
        Ok(Each(values.iter().map(typed).collect()))
    }
}

impl<T> Each<T> {
    /// The elements of type `T`, skipping the others.
    pub fn valid(&self) -> impl Iterator<Item = &T> {
        self.0.iter().flatten()
    }
}

/// An object's fields in their order, each read as [`read`] reads an object; anything but an object has none, which
/// `lenient` turns into an empty list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entries<T>(pub Vec<(String, T)>);

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Entries(Vec::new())
    }
}

impl<'de, T: DeserializeOwned + Default> Deserialize<'de> for Entries<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = serde_json::Map::<String, Value>::deserialize(deserializer)?;
        Ok(Entries(fields.into_iter().map(|(k, v)| (k, read(&v))).collect()))
    }
}

impl<T> Entries<T> {
    pub fn get(&self, key: &str) -> Option<&T> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// The fields' names in their order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(k, _)| k.as_str())
    }
}

/// A message with the details an agent adds to it on a line of their own, when there are any.
pub fn with_details(message: &str, details: Option<&str>) -> String {
    match details.filter(|d| !d.is_empty()) {
        Some(details) => format!("{message}\n{details}"),
        None => message.to_string(),
    }
}

/// A span of `ms` milliseconds; `None` for a negative or not finite one.
pub fn duration_ms(ms: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(ms / 1000.0).ok()
}

/// The moment `since` after 1970; `None` past what the clock holds.
pub fn since_epoch(since: Duration) -> Option<SystemTime> {
    UNIX_EPOCH.checked_add(since)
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

    #[derive(Debug, Default, PartialEq, Deserialize)]
    struct Inner {
        #[serde(default, deserialize_with = "lenient")]
        name: Option<String>,
    }

    #[derive(Debug, Default, PartialEq, Deserialize)]
    struct Outer {
        #[serde(default, deserialize_with = "lenient")]
        count: Option<u64>,
        #[serde(default, deserialize_with = "lenient")]
        share: Option<f64>,
        #[serde(default, deserialize_with = "lenient")]
        flag: bool,
        #[serde(default, deserialize_with = "object")]
        inner: Option<Inner>,
        #[serde(default, deserialize_with = "present")]
        seen: Option<Inner>,
        #[serde(default, deserialize_with = "non_null")]
        error: Option<Inner>,
        #[serde(default, deserialize_with = "lenient")]
        list: List<Inner>,
        #[serde(default, deserialize_with = "lenient")]
        maybe: Option<List<Inner>>,
        #[serde(default, deserialize_with = "raw")]
        kept: Option<Value>,
        #[serde(default, deserialize_with = "there")]
        named: Option<Option<String>>,
        #[serde(default, deserialize_with = "lenient")]
        each: Each<String>,
        #[serde(default, deserialize_with = "lenient")]
        entries: Entries<Inner>,
    }

    #[test]
    fn fields_of_another_type_read_as_missing() {
        let wrong = json!({"count": -1, "share": "x", "flag": 1, "inner": ["positional"], "list": {"name": "a"},
            "maybe": "no", "extra": true});
        assert_eq!(read::<Outer>(&wrong), Outer::default());
        assert_eq!(read::<Outer>(&json!(["a", 1])), Outer::default());
        assert_eq!(read::<Outer>(&Value::Null), Outer::default());
        let float = read::<Outer>(&json!({"count": 1.0, "share": 3}));
        assert_eq!((float.count, float.share), (None, Some(3.0)));
    }

    #[test]
    fn presence_and_lists_keep_what_a_lookup_by_name_tells() {
        let null = read::<Outer>(&json!({"seen": null, "error": null}));
        assert_eq!((null.seen, null.error), (Some(Inner::default()), None));
        let shapeless = read::<Outer>(&json!({"error": "boom"}));
        assert_eq!(shapeless.error, Some(Inner::default()));
        let listed = read::<Outer>(&json!({"list": [{"name": "a"}, "b", {"name": 2}], "maybe": []}));
        let names: Vec<_> = listed.list.iter().map(|i| i.name.as_deref()).collect();
        assert_eq!(names, [Some("a"), None, None]);
        assert_eq!(listed.maybe, Some(List(Vec::new())));
        assert_eq!(read::<Outer>(&json!({"kept": null})).kept, Some(Value::Null));
        assert_eq!(read::<Outer>(&json!({"kept": [1]})).kept, Some(json!([1])));
        assert_eq!(read::<Outer>(&json!({})).kept, None);
    }

    #[test]
    fn a_present_field_lists_and_entries_keep_their_places() {
        let there = |value: Value| read::<Outer>(&json!({ "named": value })).named;
        assert_eq!(there(json!("a")), Some(Some("a".into())));
        assert_eq!(there(Value::Null), Some(None));
        assert_eq!(there(json!(5)), Some(None));
        assert_eq!(read::<Outer>(&json!({})).named, None);
        let odd = read::<Outer>(&json!({"each": ["a", 1, null, "b"], "entries": {"x": {"name": "n"}, "y": 2}}));
        assert_eq!(odd.each.0, [Some("a".into()), None, None, Some("b".into())]);
        assert_eq!(odd.each.valid().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(odd.entries.keys().collect::<Vec<_>>(), ["x", "y"]);
        assert_eq!(odd.entries.get("x").and_then(|i| i.name.as_deref()), Some("n"));
        assert_eq!(odd.entries.get("y"), Some(&Inner::default()));
        assert_eq!(odd.entries.get("z"), None);
        let wrong = read::<Outer>(&json!({"each": "a", "entries": ["x"]}));
        assert_eq!((wrong.each, wrong.entries), (Each::default(), Entries::default()));
    }

    #[test]
    fn details_follow_on_a_line_and_times_count_from_1970() {
        assert_eq!(with_details("failed", Some("why")), "failed\nwhy");
        assert_eq!(with_details("failed", Some("")), "failed");
        assert_eq!(with_details("failed", None), "failed");
        assert_eq!(duration_ms(1500.0), Some(Duration::from_millis(1500)));
        assert_eq!(duration_ms(-1.0), None);
        assert_eq!(duration_ms(f64::NAN), None);
        assert_eq!(
            since_epoch(Duration::from_secs(1)),
            Some(UNIX_EPOCH + Duration::from_secs(1))
        );
        assert_eq!(since_epoch(Duration::MAX), None);
    }
}
