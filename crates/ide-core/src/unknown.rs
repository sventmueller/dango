//! What a newer version added (E462, E482): an enum tagged by its variant's name reads a value it cannot read as the
//! JSON it came as, so one such value does not make everything around it unreadable and is passed on and stored unchanged.

use serde::de::{DeserializeOwned, Deserializer, Error};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;

/// A value this version cannot read, as it came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Unknown(Value);

impl Unknown {
    /// The kind `name` without anything in it, as a newer version would send it.
    pub fn named(name: &str) -> Unknown {
        Unknown(Value::String(name.to_owned()))
    }

    /// The kind's name.
    pub fn kind(&self) -> &str {
        match &self.0 {
            Value::String(kind) => kind,
            Value::Object(tagged) => tagged.keys().next().map_or("", String::as_str),
            _ => "",
        }
    }

    /// What came.
    pub fn value(&self) -> &Value {
        &self.0
    }
}

/// An enum tagged by its variant's name.
pub trait Tagged: Sized {
    /// Reads one of the variants this version knows.
    fn known<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error>;
}

/// A `T` as read, or what came where this version cannot read it: a variant it does not know, or one it knows with
/// something inside that it does not.
#[derive(Debug, Clone, PartialEq)]
pub struct Read<T>(pub Result<T, Unknown>);

impl<'de, T: Tagged> Deserialize<'de> for Read<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Read<T>, D::Error> {
        let came = Box::<RawValue>::deserialize(deserializer)?;
        let error = match T::known(&mut serde_json::Deserializer::from_str(came.get())) {
            Ok(known) => return Ok(Read(Ok(known))),
            Err(error) => error,
        };
        let value: Value = serde_json::from_str(came.get()).map_err(D::Error::custom)?;
        let unknown = Unknown(value);
        if unknown.kind().is_empty() {
            return Err(D::Error::custom(error));
        }
        Ok(Read(Err(unknown)))
    }
}

/// Reads a list, leaving out the entries this version cannot read.
pub fn readable<'de, D: Deserializer<'de>, T: DeserializeOwned>(deserializer: D) -> Result<Vec<T>, D::Error> {
    let entries = Vec::<Box<RawValue>>::deserialize(deserializer)?;
    Ok((entries.iter())
        .filter_map(|entry| serde_json::from_str(entry.get()).ok())
        .collect())
}

/// Reads a value, `None` for one this version cannot read.
pub fn readable_value<'de, D: Deserializer<'de>, T: DeserializeOwned>(deserializer: D) -> Result<Option<T>, D::Error> {
    let came = Box::<RawValue>::deserialize(deserializer)?;
    Ok(serde_json::from_str(came.get()).ok())
}

/// Reads a value, `T`'s default for one this version cannot read.
pub fn readable_or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    readable_value(deserializer).map(Option::unwrap_or_default)
}

/// Reads and writes an enum derived with `#[serde(remote = "Self")]` whose variant `Unknown` keeps what it does not know.
#[macro_export]
macro_rules! keeps_unknown {
    ($kind:ident) => {
        impl $crate::unknown::Tagged for $kind {
            fn known<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<$kind, D::Error> {
                $kind::deserialize(deserializer)
            }
        }

        impl<'de> serde::Deserialize<'de> for $kind {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<$kind, D::Error> {
                let read = <$crate::unknown::Read<$kind> as serde::Deserialize>::deserialize(deserializer)?;
                Ok(read.0.unwrap_or_else($kind::Unknown))
            }
        }

        impl serde::Serialize for $kind {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                match self {
                    $kind::Unknown(came) => serde::Serialize::serialize(came, serializer),
                    known => $kind::serialize(known, serializer),
                }
            }
        }
    };
}

/// Reads an enum derived with `#[serde(remote = "Self")]` with `$instead` of the [`Unknown`] in place of what it does not
/// know, for answers that are read once and neither stored nor passed on.
#[macro_export]
macro_rules! reads_unknown_as {
    ($kind:ident, $instead:expr) => {
        impl $crate::unknown::Tagged for $kind {
            fn known<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<$kind, D::Error> {
                $kind::deserialize(deserializer)
            }
        }

        impl<'de> serde::Deserialize<'de> for $kind {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<$kind, D::Error> {
                let read = <$crate::unknown::Read<$kind> as serde::Deserialize>::deserialize(deserializer)?;
                Ok(read.0.unwrap_or_else($instead))
            }
        }

        impl serde::Serialize for $kind {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                $kind::serialize(self, serializer)
            }
        }
    };
}

pub use {keeps_unknown, reads_unknown_as};

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Colour {
        Red,
        Green,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case", remote = "Self")]
    enum Shape {
        Dot,
        Line(Colour),
        #[serde(skip)]
        Unknown(Unknown),
    }

    keeps_unknown!(Shape);

    #[test]
    fn a_known_kind_reads_and_anything_new_in_it_keeps_the_whole_value() {
        assert_eq!(serde_json::from_str::<Shape>(r#""dot""#).unwrap(), Shape::Dot);
        assert_eq!(
            serde_json::from_str::<Shape>(r#"{"line":"red"}"#).unwrap(),
            Shape::Line(Colour::Red)
        );
        for came in [
            r#""cube""#,
            r#"{"cube":{"z":1.50,"a":[]}}"#,
            r#"{"line":"mauve"}"#,
            r#"{"line":"red","more":1}"#,
        ] {
            let read: Shape = serde_json::from_str(came).unwrap();
            assert!(matches!(read, Shape::Unknown(_)), "{came}");
            let sent: Value = serde_json::to_value(&read).unwrap();
            assert_eq!(
                sent,
                serde_json::from_str::<Value>(came).unwrap(),
                "passed on as it came"
            );
        }
        for broken in ["7", "[]", "{}", "null"] {
            assert!(serde_json::from_str::<Shape>(broken).is_err(), "{broken} has no kind");
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case", remote = "Self")]
    enum Light {
        On,
        Off,
    }

    reads_unknown_as!(Light, |_| Light::Off);

    #[test]
    fn a_kind_read_once_has_a_stand_in_for_what_it_does_not_know() {
        for (came, read) in [
            (r#""on""#, Light::On),
            (r#""off""#, Light::Off),
            (r#"{"dimmed":3}"#, Light::Off),
        ] {
            assert_eq!(serde_json::from_str::<Light>(came).unwrap(), read, "{came}");
        }
        assert_eq!(serde_json::to_string(&Light::On).unwrap(), r#""on""#);
        assert!(serde_json::from_str::<Light>("7").is_err());
    }

    #[test]
    fn a_list_leaves_out_only_the_entries_that_cannot_be_read() {
        let text = r#"["red","mauve","green"]"#;
        let read: Vec<Colour> = readable(&mut serde_json::Deserializer::from_str(text)).unwrap();
        assert_eq!(read, [Colour::Red, Colour::Green]);
        let from_value: Vec<Colour> = readable(json!(["mauve", "red"])).unwrap();
        assert_eq!(from_value, [Colour::Red]);
        assert_eq!(readable_value::<_, Colour>(json!("mauve")).unwrap(), None);
    }
}
