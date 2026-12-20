//! The lines added and removed as an object that names them; the pair older versions wrote reads too. `ide-core`, where
//! the other crates have such forms, does not build for iOS.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Serialize, Deserialize)]
struct ChangedLines {
    added: u32,
    removed: u32,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Came {
    Named(ChangedLines),
    Pair(u32, u32),
}

#[expect(clippy::ref_option, reason = "serde's `with` hands the field over by reference")]
pub(crate) fn serialize<S: Serializer>(lines: &Option<(u32, u32)>, serializer: S) -> Result<S::Ok, S::Error> {
    lines
        .map(|(added, removed)| ChangedLines { added, removed })
        .serialize(serializer)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<(u32, u32)>, D::Error> {
    Ok(Option::<Came>::deserialize(deserializer)?.map(|came| match came {
        Came::Named(ChangedLines { added, removed }) | Came::Pair(added, removed) => (added, removed),
    }))
}
