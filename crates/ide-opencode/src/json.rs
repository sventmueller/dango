//! The shapes OpenCode's answers share, read as leniently as `ide_agent_core::json` reads: a field of another type
//! reads as missing, and unknown fields are skipped.

use ide_agent_core::json::{List, lenient, object};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// The payload `value` holds, read without copying it first; the default when it is no object, and when it does not
/// read as one, which is reported.
pub(crate) fn take<T: DeserializeOwned + Default>(value: Value) -> T {
    if value.is_object() {
        T::deserialize(value).unwrap_or_else(|error| {
            ide_core::diag::report(&format!("reading OpenCode's {}", std::any::type_name::<T>()), error);
            T::default()
        })
    } else {
        T::default()
    }
}

/// An answer with an object as its `data`; `T`'s default when it holds anything else.
#[derive(Debug, Default, Deserialize)]
#[serde(bound = "T: DeserializeOwned + Default")]
pub(crate) struct Data<T> {
    #[serde(default, deserialize_with = "object")]
    pub(crate) data: T,
}

/// A list answer; `None` when its `data` is no array.
#[derive(Debug, Default, Deserialize)]
#[serde(bound = "T: DeserializeOwned + Default")]
pub(crate) struct Listed<T> {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) data: Option<List<T>>,
}

/// A page of a list answer whose items go on as they came, and where the next page starts.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Page {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) data: Vec<Value>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) cursor: Cursor,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Cursor {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) next: Option<String>,
}

/// An object none of whose fields is read; as `Option<Object>` read by `object` it tells whether one is there.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Object {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Debug, Default, PartialEq, Deserialize)]
    struct Named {
        #[serde(default, deserialize_with = "lenient")]
        name: Option<String>,
    }

    #[test]
    fn data_reads_only_an_object() {
        let read = |value: Value| take::<Data<Named>>(value).data;
        assert_eq!(read(json!({"data": {"name": "a"}})).name.as_deref(), Some("a"));
        assert_eq!(read(json!({"data": ["a"]})), Named::default());
        assert_eq!(read(json!({"data": null})), Named::default());
        assert_eq!(read(json!(["a"])), Named::default());
        let maybe = |value: Value| take::<Data<Option<Named>>>(value).data;
        assert!(maybe(json!({"data": {}})).is_some());
        assert!(maybe(json!({"data": "x"})).is_none());
        assert!(maybe(json!({})).is_none());
    }

    #[test]
    fn a_list_is_one_only_as_an_array() {
        let read = |value: Value| take::<Listed<Named>>(value).data.map(|l| l.len());
        assert_eq!(read(json!({"data": [{"name": "a"}, 1]})), Some(2));
        assert_eq!(read(json!({"data": []})), Some(0));
        assert_eq!(read(json!({"data": {"name": "a"}})), None);
        assert_eq!(read(json!({"data": null})), None);
        assert_eq!(read(json!({})), None);
    }

    #[test]
    fn a_page_keeps_its_items_and_its_cursor() {
        let page: Page = take(json!({"data": [{"a": 1}, 2], "cursor": {"next": "c"}}));
        assert_eq!(page.data, [json!({"a": 1}), json!(2)]);
        assert_eq!(page.cursor.next.as_deref(), Some("c"));
        let odd: Page = take(json!({"data": {"a": 1}, "cursor": {"next": 1}}));
        assert!(odd.data.is_empty() && odd.cursor.next.is_none());
        let shapeless: Page = take(json!({"cursor": "c"}));
        assert!(shapeless.cursor.next.is_none());
    }

    #[test]
    fn an_object_is_there_only_as_one() {
        #[derive(Default, Deserialize)]
        struct Holder {
            #[serde(default, deserialize_with = "object")]
            inner: Option<Object>,
        }
        let there = |value: Value| take::<Holder>(value).inner.is_some();
        assert!(there(json!({"inner": {"x": 1}})));
        assert!(!there(json!({"inner": [1]})));
        assert!(!there(json!({"inner": null})));
        assert!(!there(json!({})));
    }
}
