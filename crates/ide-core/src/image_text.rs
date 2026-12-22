//! The bytes of a prompt's images in JSON (docs/phase-32.md, Y1): `#[serde(with = "ide_core::image_text")]` writes
//! base64 text, and reads the list of numbers earlier programs wrote as well.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::de::{Deserializer, Error, SeqAccess, Visitor};
use serde::ser::Serializer;

/// The room set aside for a list of numbers before they arrive.
const FIRST_SPACE: usize = 64 * 1024;

/// Writes `data` as base64 text.
pub fn serialize<S: Serializer>(data: &Arc<[u8]>, serializer: S) -> Result<S::Ok, S::Error> {
    write(data, serializer)
}

/// Reads base64 text or a list of numbers.
pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Arc<[u8]>, D::Error> {
    read(deserializer).map(Arc::from)
}

/// The bytes of base64 text; `None` where it is none.
pub fn decode(text: &str) -> Option<Arc<[u8]>> {
    STANDARD.decode(text).ok().map(Arc::from)
}

/// `data` as base64 text.
pub fn encode(data: &[u8]) -> String {
    STANDARD.encode(data)
}

/// [`serialize`] for bytes held in another way.
pub(crate) fn write<S: Serializer>(data: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&encode(data))
}

/// [`deserialize`] for bytes held in another way.
pub(crate) fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    struct Either;

    impl<'de> Visitor<'de> for Either {
        type Value = Vec<u8>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("base64 text or a list of bytes")
        }

        fn visit_str<E: Error>(self, text: &str) -> Result<Vec<u8>, E> {
            STANDARD.decode(text).map_err(E::custom)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut numbers: A) -> Result<Vec<u8>, A::Error> {
            let mut bytes = Vec::with_capacity(numbers.size_hint().unwrap_or(0).min(FIRST_SPACE));
            while let Some(byte) = numbers.next_element()? {
                bytes.push(byte);
            }
            Ok(bytes)
        }
    }

    deserializer.deserialize_any(Either)
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Holds {
        #[serde(with = "super")]
        data: Arc<[u8]>,
    }

    #[test]
    fn bytes_go_as_base64_and_both_forms_read() {
        let holds = Holds {
            data: Arc::from([0, 1, 250, 255].as_slice()),
        };
        let written = serde_json::to_string(&holds).unwrap();
        assert_eq!(written, r#"{"data":"AAH6/w=="}"#);
        for form in [written.as_str(), r#"{"data":[0,1,250,255]}"#] {
            assert_eq!(serde_json::from_str::<Holds>(form).unwrap(), holds, "{form}");
        }
        for broken in [r#"{"data":"?"}"#, r#"{"data":[256]}"#, r#"{"data":7}"#] {
            assert!(serde_json::from_str::<Holds>(broken).is_err(), "{broken}");
        }
    }
}
