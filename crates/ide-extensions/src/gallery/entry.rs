//! One extension as the gallery lists it.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::id::{ExtensionId, Version};
use crate::kind::{Kind, Support};
use crate::text;

/// An extension in the gallery. The service names no licence; that is known once the package is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: ExtensionId,
    pub name: String,
    /// The latest version.
    pub version: Version,
    pub description: String,
    /// The authors' names, without their mail addresses.
    pub authors: Vec<String>,
    /// The project's web address, only if it is an HTTPS one.
    pub repository: Option<String>,
    pub schema: u64,
    /// The interface its code was built for; none without code.
    pub interface: Option<Version>,
    /// What it brings; empty where the service does not know, as for older packages.
    pub provides: BTreeSet<Kind>,
    /// Whether it brings something this version has no name for.
    pub provides_more: bool,
    /// When the version came out, as the service writes it.
    pub published_at: String,
    pub downloads: u64,
}

impl Entry {
    /// The entry in `value`; none if a part is missing that it cannot do without.
    pub(super) fn read(value: &Value) -> Option<Entry> {
        let word = |key: &str| value.get(key).and_then(Value::as_str);
        let words = |key: &str| {
            let list = value.get(key).and_then(Value::as_array);
            list.into_iter().flatten().filter_map(Value::as_str)
        };
        let id = ExtensionId::new(word("id")?)?;
        let named = word("name").map(text::clean).filter(|name| !name.is_empty());
        Some(Entry {
            name: named.unwrap_or_else(|| id.to_string()),
            id,
            version: Version::new(word("version")?)?,
            description: word("description").map(text::clean).unwrap_or_default(),
            authors: words("authors").map(text::author).collect(),
            repository: word("repository").and_then(text::link),
            schema: value.get("schema_version").and_then(Value::as_u64).unwrap_or(0),
            interface: word("wasm_api_version").and_then(Version::new),
            provides: words("provides").filter_map(Kind::named).collect(),
            provides_more: words("provides").any(|name| Kind::named(name).is_none()),
            published_at: word("published_at").map(text::clean).unwrap_or_default(),
            downloads: value.get("download_count").and_then(Value::as_u64).unwrap_or(0),
        })
    }

    /// Whether it runs code of its own.
    pub fn carries_code(&self) -> bool {
        self.interface.is_some()
    }

    /// Whether the app can use its format and its code.
    pub fn support(&self) -> Support {
        Support::of(self.schema, self.interface.as_ref())
    }

    /// Whether the app may use something of it (E532). One whose contents the service does not know may bring themes, so
    /// it is offered, but not one with code where the app runs none; installing it finds out.
    pub(super) fn is_offered(&self) -> bool {
        if self.provides.is_empty() && !self.provides_more {
            return cfg!(feature = "languages") || !self.carries_code();
        }
        self.provides.iter().any(|kind| kind.is_used())
    }
}
