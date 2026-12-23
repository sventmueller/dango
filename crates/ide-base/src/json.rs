//! How values read in the JSON other programs see (E488): times and durations as milliseconds, pairs as objects whose
//! fields have names, a result as `ok` or `error`. `#[serde(with = "As::<…>")]` names the form of a field; each form
//! also reads what serde derives for the plain type, as files and iCloud records of older versions hold it.

use std::collections::HashMap;
use std::hash::Hash;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::{DeserializeOwned, Deserializer, Error};
use serde::ser::{SerializeMap as _, Serializer};
use serde::{Deserialize, Serialize};

mod field;

pub use field::{named_field, named_or_bare};

/// The largest whole number every reader of JSON takes exactly, as JavaScript holds all of them as doubles.
pub const LARGEST_NUMBER: u64 = (1 << 53) - 1;

/// The form a [`Form::Plain`] has in JSON.
pub trait Form {
    /// The type of the field.
    type Plain;

    /// Writes `plain` in this form.
    fn write<S: Serializer>(plain: &Self::Plain, serializer: S) -> Result<S::Ok, S::Error>;

    /// Reads this form or an older one.
    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self::Plain, D::Error>;
}

/// The form `F` for serde's `with`.
pub struct As<F>(PhantomData<F>);

impl<F: Form> As<F> {
    /// Writes `plain` in the form `F`.
    pub fn serialize<S: Serializer>(plain: &F::Plain, serializer: S) -> Result<S::Ok, S::Error> {
        F::write(plain, serializer)
    }

    /// Reads the form `F`.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<F::Plain, D::Error> {
        F::read(deserializer)
    }
}

/// A value that writes itself in the form `F`.
pub struct Written<'a, F: Form>(pub &'a F::Plain);

impl<F: Form> Serialize for Written<'_, F> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        F::write(self.0, serializer)
    }
}

/// A value read from the form `F`.
pub struct Came<F: Form>(pub F::Plain);

impl<'de, F: Form> Deserialize<'de> for Came<F> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Came<F>, D::Error> {
        F::read(deserializer).map(Came)
    }
}

/// What serde derives for `T`, for a part of another form.
pub struct Keep<T>(PhantomData<T>);

impl<T: Serialize + DeserializeOwned> Form for Keep<T> {
    type Plain = T;

    fn write<S: Serializer>(plain: &T, serializer: S) -> Result<S::Ok, S::Error> {
        plain.serialize(serializer)
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<T, D::Error> {
        T::deserialize(deserializer)
    }
}

/// Milliseconds as a number, or the seconds and nanoseconds serde derives.
#[derive(Deserialize)]
#[serde(untagged)]
enum Span {
    Millis(u64),
    Parts {
        #[serde(alias = "secs_since_epoch")]
        secs: u64,
        #[serde(alias = "nanos_since_epoch")]
        nanos: u32,
    },
}

/// A [`Duration`] in milliseconds.
pub struct Millis;

impl Form for Millis {
    type Plain = Duration;

    fn write<S: Serializer>(plain: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(u64::try_from(plain.as_millis()).unwrap_or(u64::MAX))
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        Ok(match Span::deserialize(deserializer)? {
            Span::Millis(millis) => Duration::from_millis(millis),
            Span::Parts { secs, nanos } => Duration::from_secs(secs).saturating_add(Duration::from_nanos(nanos.into())),
        })
    }
}

/// A [`SystemTime`] in milliseconds since 1970; one before that is written as 0.
pub struct Time;

impl Form for Time {
    type Plain = SystemTime;

    fn write<S: Serializer>(plain: &SystemTime, serializer: S) -> Result<S::Ok, S::Error> {
        Millis::write(&plain.duration_since(UNIX_EPOCH).unwrap_or_default(), serializer)
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SystemTime, D::Error> {
        UNIX_EPOCH
            .checked_add(Millis::read(deserializer)?)
            .ok_or_else(|| D::Error::custom("a time out of range"))
    }
}

/// `time` as [`Time`] carries it, without what is below a millisecond.
pub fn whole_millis(time: SystemTime) -> SystemTime {
    let millis = time.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    UNIX_EPOCH + Duration::from_millis(u64::try_from(millis).unwrap_or(u64::MAX))
}

/// An `F` or null; the field needs `#[serde(default)]` where it may be left out.
pub struct Maybe<F>(PhantomData<F>);

impl<F: Form> Form for Maybe<F> {
    type Plain = Option<F::Plain>;

    fn write<S: Serializer>(plain: &Option<F::Plain>, serializer: S) -> Result<S::Ok, S::Error> {
        plain.as_ref().map(Written::<F>).serialize(serializer)
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<F::Plain>, D::Error> {
        Ok(Option::<Came<F>>::deserialize(deserializer)?.map(|came| came.0))
    }
}

/// An `F` or null, where what this version cannot read of it reads as `None` too.
pub struct Readable<F>(PhantomData<F>);

impl<F: Form> Form for Readable<F> {
    type Plain = Option<F::Plain>;

    fn write<S: Serializer>(plain: &Option<F::Plain>, serializer: S) -> Result<S::Ok, S::Error> {
        Maybe::<F>::write(plain, serializer)
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<F::Plain>, D::Error> {
        Ok(crate::unknown::readable_value::<D, Came<F>>(deserializer)?.map(|came| came.0))
    }
}

/// A list of `F`s.
pub struct List<F>(PhantomData<F>);

impl<F: Form> Form for List<F> {
    type Plain = Vec<F::Plain>;

    fn write<S: Serializer>(plain: &Vec<F::Plain>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(plain.iter().map(Written::<F>))
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<F::Plain>, D::Error> {
        let came = Vec::<Came<F>>::deserialize(deserializer)?;
        Ok(came.into_iter().map(|came| came.0).collect())
    }
}

/// The `F`s of a map.
pub struct Values<K, F>(PhantomData<(K, F)>);

impl<K: Serialize + DeserializeOwned + Eq + Hash, F: Form> Form for Values<K, F> {
    type Plain = HashMap<K, F::Plain>;

    fn write<S: Serializer>(plain: &HashMap<K, F::Plain>, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(plain.len()))?;
        for (key, value) in plain {
            map.serialize_entry(key, &Written::<F>(value))?;
        }
        map.end()
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<HashMap<K, F::Plain>, D::Error> {
        let came = HashMap::<K, Came<F>>::deserialize(deserializer)?;
        Ok(came.into_iter().map(|(key, came)| (key, came.0)).collect())
    }
}

/// An `F` behind an [`Arc`].
pub struct Shared<F>(PhantomData<F>);

impl<F: Form> Form for Shared<F> {
    type Plain = Arc<F::Plain>;

    fn write<S: Serializer>(plain: &Arc<F::Plain>, serializer: S) -> Result<S::Ok, S::Error> {
        F::write(plain, serializer)
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Arc<F::Plain>, D::Error> {
        F::read(deserializer).map(Arc::new)
    }
}

/// What went well as `{"ok": …}` and what did not as `{"error": …}`.
pub struct Outcome<T, E>(PhantomData<(T, E)>);

impl<T: Form, E: Form> Form for Outcome<T, E> {
    type Plain = Result<T::Plain, E::Plain>;

    fn write<S: Serializer>(plain: &Self::Plain, serializer: S) -> Result<S::Ok, S::Error> {
        match plain {
            Ok(value) => serializer.serialize_newtype_variant("Result", 0, "ok", &Written::<T>(value)),
            Err(error) => serializer.serialize_newtype_variant("Result", 1, "error", &Written::<E>(error)),
        }
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self::Plain, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case", bound = "T: Form, E: Form")]
        enum Either<T: Form, E: Form> {
            #[serde(alias = "Ok")]
            Ok(Came<T>),
            #[serde(alias = "Err")]
            Error(Came<E>),
        }

        Ok(match Either::<T, E>::deserialize(deserializer)? {
            Either::Ok(came) => Ok(came.0),
            Either::Error(came) => Err(came.0),
        })
    }
}

/// Bytes as base64 text, or the list of numbers serde derives.
pub struct Bytes;

impl Form for Bytes {
    type Plain = Vec<u8>;

    fn write<S: Serializer>(plain: &Vec<u8>, serializer: S) -> Result<S::Ok, S::Error> {
        crate::image_text::write(plain, serializer)
    }

    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        crate::image_text::read(deserializer)
    }
}

/// Declares the form of a tuple as an object whose fields have the names given, in the tuple's order; a list of them
/// reads too. A field's own form follows `as`.
#[macro_export]
macro_rules! named_fields {
    ($(#[$doc:meta])* $vis:vis $name:ident { $($field:ident: $type:ty $(as $form:ty)?),+ $(,)? }) => {
        $(#[$doc])*
        $vis struct $name;

        impl $crate::json::Form for $name {
            type Plain = ($($type,)+);

            fn write<S: ::serde::Serializer>(plain: &Self::Plain, serializer: S) -> Result<S::Ok, S::Error> {
                use ::serde::ser::SerializeStruct as _;
                let ($($field,)+) = plain;
                let mut fields = serializer.serialize_struct(stringify!($name), [$(stringify!($field)),+].len())?;
                $(fields.serialize_field(
                    stringify!($field),
                    &$crate::json::Written::<$crate::named_fields!(@form $type $(, $form)?)>($field),
                )?;)+
                fields.end()
            }

            fn read<'de, D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self::Plain, D::Error> {
                #[derive(::serde::Deserialize)]
                struct Fields {
                    $($field: $crate::json::Came<$crate::named_fields!(@form $type $(, $form)?)>,)+
                }
                let came = <Fields as ::serde::Deserialize>::deserialize(deserializer)?;
                Ok(($(came.$field.0,)+))
            }
        }
    };
    (@form $type:ty, $form:ty) => { $form };
    (@form $type:ty) => { $crate::json::Keep<$type> };
}

pub use named_fields;

named_fields! {
    /// The first and the last line of a range, counted from 1.
    pub Lines { first: u32, last: u32 }
}

named_fields! {
    /// How many lines a change added and removed.
    pub LineCounts { added: usize, removed: usize }
}

named_fields! {
    /// An environment variable or an HTTP header.
    pub NameValue { name: String, value: String }
}

named_fields! {
    /// A choice by the value that picks it and the name the user reads.
    pub NamedChoice { value: String, name: String }
}

named_fields! {
    /// A file or folder under the name the user reads.
    pub NamedPath { name: String, path: PathBuf }
}

#[cfg(test)]
mod tests;
