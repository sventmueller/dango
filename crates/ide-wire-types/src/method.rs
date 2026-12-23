//! A method with its params, as the calls and events of the core and of each add-on are written: an enum tagged by
//! `method` with its content under `params`.

use std::borrow::Cow;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::{Content, Refusal, refusal};

/// A method's name and its params as JSON.
#[derive(Serialize, Deserialize)]
pub(crate) struct Method<'a> {
    #[serde(borrow, rename = "method")]
    pub(crate) name: Cow<'a, str>,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    pub(crate) params: Option<&'a RawValue>,
}

impl<'a> Method<'a> {
    pub(crate) fn split(json: &'a str) -> serde_json::Result<Method<'a>> {
        serde_json::from_str(json)
    }

    /// The add-on in front of the name and the rest behind it.
    pub(crate) fn subject(&self) -> Option<(&str, &str)> {
        self.name
            .split_once('/')
            .filter(|(subject, verb)| !subject.is_empty() && !verb.is_empty())
    }

    /// The method with its params as one value, which [`Content::read_method`] reads.
    pub(crate) fn joined(&self) -> serde_json::Result<Content> {
        Content::of(self)
    }

    /// The method as one of the enum `T`, or why it is none. A method without params takes whatever a newer peer gives
    /// it, and one whose params are all optional may come without any.
    pub(crate) fn read<T: DeserializeOwned>(&self) -> Result<T, Refusal> {
        let broken = |error: serde_json::Error| Refusal::coded(refusal::MALFORMED, error.to_string());
        if !crate::variant::under_key::<T>("method", &self.name) {
            let why = format!("`{}` is not known here", self.name);
            return Err(Refusal::coded(refusal::UNKNOWN, why));
        }
        let name = Content::of(self.name.as_ref()).map_err(broken)?;
        let params = self.params.map_or("{}", RawValue::get);
        // Serde reads raw JSON only behind the tag.
        let whole = format!(r#"{{"method":{},"params":{params}}}"#, name.text());
        serde_json::from_str(&whole).or_else(|error| {
            let alone = format!(r#"{{"method":{}}}"#, name.text());
            serde_json::from_str(&alone).map_err(|_| broken(error))
        })
    }
}

impl Content {
    /// The call or event of an add-on it holds, as a `T` tagged by `method` with its `params`, or the refusal of one
    /// that carries it.
    pub fn read_method<T: DeserializeOwned>(&self) -> Result<T, Refusal> {
        let method =
            Method::split(self.text()).map_err(|error| Refusal::coded(refusal::MALFORMED, error.to_string()))?;
        method.read()
    }

    /// The method the call or event of an add-on it holds is tagged by.
    pub fn method(&self) -> Option<String> {
        Method::split(self.text()).ok().map(|method| method.name.into_owned())
    }

    /// The client's id `once` among the params of the call of an add-on it holds, if the call carries one.
    pub fn once(&self) -> Option<String> {
        #[derive(Deserialize)]
        struct Params {
            #[serde(default)]
            once: Option<String>,
        }
        let method = Method::split(self.text()).ok()?;
        serde_json::from_str::<Params>(method.params?.get()).ok()?.once
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "method", content = "params", rename_all = "snake_case")]
    enum Asked {
        Stop,
        List { folder: Option<String> },
        Send { text: String, held: Vec<u8> },
    }

    fn read(json: &str) -> Result<Asked, Refusal> {
        Content::from_text(json.to_owned()).unwrap().read_method()
    }

    #[test]
    fn a_method_reads_with_whatever_a_newer_peer_adds() {
        for json in [
            r#"{"method":"stop"}"#,
            r#"{"method":"stop","params":{}}"#,
            r#"{"params":{"gently":true},"method":"stop"}"#,
        ] {
            assert_eq!(read(json), Ok(Asked::Stop), "{json}");
        }
        for json in [r#"{"method":"list"}"#, r#"{"method":"list","params":{"deep":1}}"#] {
            assert_eq!(read(json), Ok(Asked::List { folder: None }), "{json}");
        }
        let sent = Asked::Send {
            text: "x".into(),
            held: vec![1],
        };
        assert_eq!(read(&serde_json::to_string(&sent).unwrap()), Ok(sent));
    }

    #[test]
    fn an_unknown_method_is_told_from_a_broken_one() {
        assert!(
            read(r#"{"method":"dance","params":{}}"#)
                .unwrap_err()
                .is(refusal::UNKNOWN)
        );
        for broken in [
            r#"{"method":"send"}"#,
            r#"{"method":"send","params":{"text":7}}"#,
            r#"{"params":{}}"#,
        ] {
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
}
