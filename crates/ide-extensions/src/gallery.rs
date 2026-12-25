//! The gallery (E533): the list and the search of Zed's server, what is new of the installed extensions, and where a
//! package is downloaded. Nothing vouches for the service (R193), so every answer is kept with its time and an installed
//! extension never needs it.
//!
//! A request carries the words searched for, the kind and ids, and nothing about the user, the Mac or the app.

mod cache;
mod entry;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use ide_core::{clock, diag};
use ide_net::{Http, Net};
use serde::Deserialize;
use serde_json::Value;

use crate::error::Error;
use crate::id::{ExtensionId, Version};
use crate::kind::{INTERFACES, Kind, NEWEST_SCHEMA, Support};
use cache::Cache;

pub use entry::Entry;

const API: &str = "https://api.zed.dev/extensions";
/// The gallery's operator, as the user reads of it (R202).
pub const OPERATOR: &str = "zed.dev";

/// The name requests go by, which tells the service neither the app nor its version.
const CLIENT: &str = "extensions-client";

/// The most entries the service puts into an answer; whoever needs more has to search (E533).
pub const LONGEST_LIST: usize = 1000;

/// The most bytes of an answer that are read; the full list has about half a megabyte.
const LONGEST_ANSWER: u64 = 16 * 1024 * 1024;

/// The most characters of a search that are sent.
const LONGEST_SEARCH: usize = 100;

/// How many extensions one question for updates names, so that its address stays short.
const PER_QUESTION: usize = 50;

/// An interface later than any there will be, to hear of versions the app cannot run yet.
const ANY_INTERFACE: &str = "99.0.0";

/// The network client for the gallery, which names no product.
pub fn client() -> Http {
    Http::called(CLIENT)
}

/// The gallery as an app asks it.
pub struct Gallery {
    net: Arc<dyn Net>,
    cache: Cache,
}

/// What the gallery answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Listing {
    /// Most downloaded first, without those the app could use nothing of.
    pub entries: Vec<Entry>,
    /// When the service answered, in milliseconds since 1970.
    pub as_of: u64,
    /// Whether the answer reached the service's limit, so that a search finds more.
    pub is_cut: bool,
    /// Why this is an earlier answer and no new one, as without a network.
    pub outdated: Option<String>,
}

/// A newer version of an installed extension.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub id: ExtensionId,
    pub installed: Version,
    /// The newest version the app can use, if it is newer than the installed one.
    pub entry: Option<Entry>,
    /// A still newer version that needs a newer app (R200).
    pub needs_app: Option<Version>,
}

/// An answer with its entries still unread, so that one of another shape does not cost the rest.
#[derive(Deserialize)]
struct Answer {
    data: Vec<Value>,
}

impl Gallery {
    /// The gallery reached through `net`, as [`client`] gives, keeping answers in the folder `cache`.
    pub fn new(net: Arc<dyn Net>, cache: PathBuf) -> Gallery {
        Gallery {
            net,
            cache: Cache::new(cache),
        }
    }

    /// The most downloaded extensions, only those with `kind` if one is given.
    pub fn list(&self, kind: Option<Kind>) -> Result<Listing, Error> {
        self.search("", kind)
    }

    /// The extensions the service finds for `words`. Without an answer it is the one kept from the last time, which says
    /// so, and an error only where there is none.
    ///
    /// The service does not know what some older packages bring; they are found without a `kind` alone.
    pub fn search(&self, words: &str, kind: Option<Kind>) -> Result<Listing, Error> {
        let words = trimmed(words);
        let mut address = format!("{API}?max_schema_version={NEWEST_SCHEMA}");
        if !words.is_empty() {
            address += &format!("&filter={}", encoded(&words));
        }
        if let Some(kind) = kind {
            address += &format!("&provides={}", kind.name());
        }
        match self.ask(&address) {
            Ok(data) => {
                let as_of = clock::now_ms();
                if let Err(error) = self.cache.keep(&words, kind, as_of, &data) {
                    diag::report("extension gallery cache", error);
                }
                Ok(listing(&data, as_of, None))
            }
            Err(error) => {
                let kept = self.kept(&words, kind)?;
                let outdated = Some(error.to_string());
                kept.map(|kept| Listing { outdated, ..kept })
                    .ok_or(Error::Network(error))
            }
        }
    }

    /// The answer kept from the last such search, to show while a new one is on its way.
    pub fn kept(&self, words: &str, kind: Option<Kind>) -> Result<Option<Listing>, Error> {
        let kept = self.cache.read(&trimmed(words), kind)?;
        Ok(kept.map(|(as_of, data)| listing(&data, as_of, None)))
    }

    /// What is new of the extensions in `installed`, those from the gallery; the others have no entry in the answer.
    pub fn updates(&self, installed: &[(ExtensionId, Version)]) -> Result<Vec<Update>, Error> {
        let mut updates = Vec::new();
        for some in installed.chunks(PER_QUESTION) {
            let ids: Vec<&str> = some.iter().map(|(id, _)| id.as_str()).collect();
            let newest = self.latest(&ids, ANY_INTERFACE)?;
            let unusable: Vec<&str> = newest
                .iter()
                .filter(|entry| entry.support() != Support::Works)
                .map(|entry| entry.id.as_str())
                .collect();
            let usable = if unusable.is_empty() {
                Vec::new()
            } else {
                self.latest(&unusable, INTERFACES[1])?
            };
            for (id, installed) in some {
                let find = |entries: &[Entry]| entries.iter().find(|entry| entry.id == *id).cloned();
                let Some(latest) = find(&newest) else { continue };
                let works = latest.support() == Support::Works;
                let needs_app = (latest.support() == Support::TooNew && latest.version.is_newer_than(installed))
                    .then(|| latest.version.clone());
                let entry = if works { Some(latest) } else { find(&usable) };
                let entry =
                    entry.filter(|entry| entry.support() == Support::Works && entry.version.is_newer_than(installed));
                if entry.is_some() || needs_app.is_some() {
                    updates.push(Update {
                        id: id.clone(),
                        installed: installed.clone(),
                        entry,
                        needs_app,
                    });
                }
            }
        }
        Ok(updates)
    }

    /// The latest version of each of `ids` whose code needs at most the interface `newest`.
    fn latest(&self, ids: &[&str], newest: &str) -> Result<Vec<Entry>, Error> {
        // The service refuses the question unless both ranges are complete.
        let address = format!(
            "{API}/updates?min_schema_version=0&max_schema_version={NEWEST_SCHEMA}&min_wasm_api_version=0.0.0\
             &max_wasm_api_version={newest}&ids={}",
            ids.join(",")
        );
        Ok(entries(&self.ask(&address).map_err(Error::Network)?))
    }

    /// The data of the service's answer to `address`.
    fn ask(&self, address: &str) -> io::Result<Vec<Value>> {
        let text = self.net.get_text(address, LONGEST_ANSWER)?;
        let answer: Answer = serde_json::from_str(&text)?;
        Ok(answer.data)
    }
}

/// Where the package `id` in `version` is downloaded; the service sends the request on to a storage service.
pub(crate) fn download_address(id: &ExtensionId, version: &Version) -> String {
    format!("{API}/{id}/{}/download", encoded(version.as_str()))
}

fn listing(data: &[Value], as_of: u64, outdated: Option<String>) -> Listing {
    let mut entries = entries(data);
    entries.retain(Entry::is_offered);
    Listing {
        entries,
        as_of,
        is_cut: data.len() >= LONGEST_LIST,
        outdated,
    }
}

/// The entries of `data`; one this version cannot read is left out.
fn entries(data: &[Value]) -> Vec<Entry> {
    data.iter().filter_map(Entry::read).collect()
}

/// The words of a search as they are sent and kept.
fn trimmed(words: &str) -> String {
    words.trim().chars().take(LONGEST_SEARCH).collect()
}

/// `text` as a part of an address.
fn encoded(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
    text.bytes()
        .map(|b| {
            if plain(b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
