//! What the store keeps beside the files of a version: where they came from and when.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};

use crate::id::{Digest, ExtensionId, Key, Version};

const FILE: &str = "record.json";

/// Where a package came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Origin {
    Gallery,
    /// A folder on this Mac.
    Folder {
        path: PathBuf,
    },
    /// An archive on this Mac.
    Archive {
        path: PathBuf,
    },
    /// A git repository.
    Git {
        address: String,
        /// The commit it was at, in full (E534).
        revision: String,
    },
}

/// The record of a version, written once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    pub(crate) key: Key,
    pub(crate) name: String,
    pub(crate) origin: Origin,
    pub(crate) installed_at: u64,
    pub(crate) archive_sha256: Option<String>,
}

impl Record {
    pub(super) fn read(folder: &Path) -> io::Result<Record> {
        atomic_write::read_json(&folder.join(FILE))?.ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    pub(super) fn write(&self, folder: &Path) -> io::Result<()> {
        atomic_write::write_json(&folder.join(FILE), self)
    }
}

/// The keys of the versions below `versions`, which the names of the folders give.
pub(super) fn keys(versions: &Path) -> io::Result<Vec<Key>> {
    let mut keys = Vec::new();
    for id in names(versions)? {
        let Some(id) = id.to_str().and_then(ExtensionId::new) else {
            continue;
        };
        for version in names(&versions.join(id.as_str()))? {
            let Some(version) = version.to_str().and_then(Version::new) else {
                continue;
            };
            for sha256 in names(&versions.join(id.as_str()).join(version.as_str()))? {
                if let Some(sha256) = sha256.to_str().and_then(Digest::new) {
                    keys.push(Key {
                        id: id.clone(),
                        version: version.clone(),
                        sha256,
                    });
                }
            }
        }
    }
    Ok(keys)
}

/// The names of the folders in `folder`.
fn names(folder: &Path) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            names.push(entry.file_name());
        }
    }
    Ok(names)
}
