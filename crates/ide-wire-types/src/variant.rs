//! Telling a variant an enum does not have from one whose content does not fit, which serde reports as one kind of
//! error (docs/phase-32.md, E482).

use std::fmt;

use serde::de::value::{MapDeserializer, StrDeserializer};
use serde::de::{DeserializeOwned, Error, IntoDeserializer};

/// Why reading a bare tag failed, as far as it tells whether the enum has the variant.
#[derive(Debug)]
enum Probe {
    UnknownVariant,
    Else,
}

impl fmt::Display for Probe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Probe {}

impl Error for Probe {
    fn custom<T: fmt::Display>(_: T) -> Probe {
        Probe::Else
    }

    fn unknown_variant(_: &str, _: &'static [&'static str]) -> Probe {
        Probe::UnknownVariant
    }
}

/// Whether the enum `T`, whose variant stands under `key`, has one called `name`.
pub(crate) fn under_key<T: DeserializeOwned>(key: &'static str, name: &str) -> bool {
    let tag: StrDeserializer<'_, Probe> = name.into_deserializer();
    let read = T::deserialize(MapDeserializer::new(std::iter::once((key, tag))));
    !matches!(read, Err(Probe::UnknownVariant))
}

/// Whether the enum `T`, whose variant stands before its content, has one called `name`.
pub(crate) fn outside<T: DeserializeOwned>(name: &str) -> bool {
    let tag: StrDeserializer<'_, Probe> = name.into_deserializer();
    !matches!(T::deserialize(tag), Err(Probe::UnknownVariant))
}
