use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use serde_json::value::{RawValue, to_raw_value};

use crate::{Refusal, method, refusal};

/// What a message carries of a session, a thread or an add-on, kept as the JSON it was serialised to once: it goes into
/// the frame as it is, and comes out of one without being read until [`Content::read`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Content(Box<RawValue>);

impl Content {
    /// `value` serialised.
    pub fn of<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<Content> {
        to_raw_value(value).map(Content)
    }

    /// The content whose JSON is `text`.
    pub fn from_text(text: String) -> serde_json::Result<Content> {
        RawValue::from_string(text).map(Content)
    }

    pub(crate) fn raw(&self) -> &RawValue {
        &self.0
    }

    /// Its JSON.
    pub fn text(&self) -> &str {
        self.0.get()
    }

    /// What it holds, as a `T`.
    pub fn read<T: DeserializeOwned>(&self) -> serde_json::Result<T> {
        serde_json::from_str(self.text())
    }

    /// What it holds, as a `T` whose variants stand before their contents, or the refusal of a call that carries it.
    pub fn read_call<T: DeserializeOwned>(&self) -> Result<T, Refusal> {
        self.read().map_err(|error| match self.variant() {
            Some(name) if !crate::variant::outside::<T>(&name) => {
                Refusal::coded(refusal::UNKNOWN, format!("`{name}` is not known here"))
            }
            _ => Refusal::coded(refusal::MALFORMED, error.to_string()),
        })
    }

    /// The call or event of an add-on it holds, as a `T` tagged by `method` with its `params`, or the refusal of one
    /// that carries it.
    pub fn read_method<T: DeserializeOwned>(&self) -> Result<T, Refusal> {
        let method = method::Method::split(self.text())
            .map_err(|error| Refusal::coded(refusal::MALFORMED, error.to_string()))?;
        method.read()
    }

    /// The method the call or event of an add-on it holds is tagged by.
    pub fn method(&self) -> Option<String> {
        method::Method::split(self.text())
            .ok()
            .map(|method| method.name.into_owned())
    }

    /// The client's id `once` among the params of the call of an add-on it holds, if the call carries one.
    pub fn once(&self) -> Option<String> {
        #[derive(Deserialize)]
        struct Params {
            #[serde(default)]
            once: Option<String>,
        }
        let method = method::Method::split(self.text()).ok()?;
        serde_json::from_str::<Params>(method.params?.get()).ok()?.once
    }

    /// The name of the variant an enum in it has before its content, without reading the content.
    fn variant(&self) -> Option<String> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Named {
            Alone(String),
            With(std::collections::HashMap<String, IgnoredAny>),
        }
        match self.read().ok()? {
            Named::Alone(name) => Some(name),
            Named::With(fields) => fields.into_keys().next(),
        }
    }
}

impl PartialEq for Content {
    fn eq(&self, other: &Content) -> bool {
        self.text() == other.text()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_content_travels_as_the_value_it_is_even_where_that_is_a_string_of_json() {
        for value in [
            json!({"a": [1, "\"quoted\"\n"], "b": null}),
            json!("state"),
            json!("{\"a\":1}"),
            json!("7"),
            json!(null),
            json!(7),
        ] {
            let content = Content::of(&value).unwrap();
            let sent = serde_json::to_string(&content).unwrap();
            assert_eq!(sent, value.to_string());
            let back: Content = serde_json::from_str(&sent).unwrap();
            assert_eq!(back, content);
            assert_eq!(back.read::<serde_json::Value>().unwrap(), value, "{sent}");
        }
    }

    #[test]
    fn a_call_it_does_not_know_is_told_from_one_that_is_broken() {
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Asked {
            Stop,
            Send { text: String },
        }
        let read = |json: &str| Content::from_text(json.to_owned()).unwrap().read_call::<Asked>();
        assert_eq!(read(r#""stop""#), Ok(Asked::Stop));
        assert_eq!(read(r#"{"send":{"text":"x"}}"#), Ok(Asked::Send { text: "x".into() }));
        for unknown in [r#""dance""#, r#"{"dance":{"text":"x"}}"#] {
            assert!(read(unknown).unwrap_err().is(refusal::UNKNOWN), "{unknown}");
        }
        for broken in [r#"{"send":{"text":7}}"#, r#""send""#, "7", "{}"] {
            assert!(read(broken).unwrap_err().is(refusal::MALFORMED), "{broken}");
        }
    }

    #[test]
    fn the_id_of_an_add_ons_call_is_read_without_the_call() {
        let once = |json: &str| Content::from_text(json.to_owned()).unwrap().once();
        assert_eq!(
            once(r#"{"method":"new","params":{"root":"/w","once":"o1"}}"#).as_deref(),
            Some("o1")
        );
        for without in [
            r#"{"method":"new"}"#,
            r#"{"method":"new","params":{"root":"/w"}}"#,
            r#"{"method":"has","params":"/w"}"#,
            r#"{"method":"has","params":{"once":7}}"#,
        ] {
            assert_eq!(once(without), None, "{without}");
        }
    }

    #[test]
    fn the_json_is_taken_over_byte_for_byte() {
        let came = r#"{"z":1.50,"a":{"new":[ 1 ]},"z2":1e3}"#;
        let content: Content = serde_json::from_str(came).unwrap();
        assert_eq!(content.text(), came);
        assert_eq!(serde_json::to_string(&content).unwrap(), came);
    }
}
