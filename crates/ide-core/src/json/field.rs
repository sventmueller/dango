//! One value as an object of one named field, so that others can join it later.

use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// Makes a module `$module` for serde's `with` that holds a value as an object of the one field `$name`; the bare value
/// reads too, as older versions wrote it.
#[macro_export]
macro_rules! named_field {
    ($module:ident, $name:ident) => {
        mod $module {
            #[derive(::serde::Serialize)]
            struct Named<'a, T> {
                $name: &'a T,
            }

            pub(super) fn serialize<S: ::serde::Serializer, T: ::serde::Serialize>(
                $name: &T,
                serializer: S,
            ) -> Result<S::Ok, S::Error> {
                ::serde::Serialize::serialize(&Named { $name }, serializer)
            }

            pub(super) fn deserialize<'de, D: ::serde::Deserializer<'de>, T: ::serde::de::DeserializeOwned>(
                deserializer: D,
            ) -> Result<T, D::Error> {
                $crate::json::named_or_bare(stringify!($name), deserializer)
            }
        }
    };
}

pub use named_field;

/// What the field `name` of an object holds, or else the whole value; an object without the field holds null in it. Goes over [`Value`], as an open enum reads itself
/// from raw JSON, which serde's untagged enums do not pass through.
pub fn named_or_bare<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    name: &str,
    deserializer: D,
) -> Result<T, D::Error> {
    let came = Value::deserialize(deserializer)?;
    if let Some(value) = came.get(name).and_then(|value| T::deserialize(value).ok()) {
        return Ok(value);
    }
    let left_out = came.as_object().is_some_and(|fields| !fields.contains_key(name));
    serde_json::from_value(came).or_else(|error| match left_out {
        true => T::deserialize(Value::Null).map_err(|_| D::Error::custom(error)),
        false => Err(D::Error::custom(error)),
    })
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};
    use serde_json::{from_str, from_value, json, to_value};

    use crate::unknown::{Unknown, keeps_unknown};

    named_field!(of_mode, mode);
    named_field!(of_effort, effort);

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Effort(#[serde(with = "of_effort")] Option<String>);

    #[test]
    fn a_field_that_holds_null_may_be_left_out_and_one_of_another_type_is_refused() {
        for form in [json!({"effort": null}), json!({}), json!({"for": 3}), json!(null)] {
            assert_eq!(from_value::<Effort>(form).unwrap(), Effort(None));
        }
        assert!(from_value::<Effort>(json!({"effort": 5})).is_err());
        assert!(from_value::<Asked>(json!({"Set": {}})).is_err());
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case", remote = "Self")]
    enum Mode {
        Plan,
        #[serde(skip)]
        Unknown(Unknown),
    }

    keeps_unknown!(Mode);

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Asked {
        Set(#[serde(with = "of_mode")] Mode),
    }

    #[test]
    fn a_value_has_a_name_and_the_bare_one_reads_too() {
        let set = Asked::Set(Mode::Plan);
        assert_eq!(to_value(&set).unwrap(), json!({"Set": {"mode": "plan"}}));
        for form in [
            json!({"Set": {"mode": "plan"}}),
            json!({"Set": {"mode": "plan", "for": 3}}),
            json!({"Set": "plan"}),
        ] {
            assert_eq!(from_str::<Asked>(&form.to_string()).unwrap(), set);
            assert_eq!(from_value::<Asked>(form).unwrap(), set);
        }
    }

    #[test]
    fn what_a_newer_version_names_stays_as_it_came() {
        let newer = json!({"Set": {"mode": {"careful": 3}}});
        let set: Asked = from_str(&newer.to_string()).unwrap();
        assert!(matches!(set, Asked::Set(Mode::Unknown(_))));
        assert_eq!(to_value(&set).unwrap(), newer);
    }
}
