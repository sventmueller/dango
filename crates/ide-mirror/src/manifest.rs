//! What the copy holds, kept beside it: who the server and folder are (E209), and for every file of the copy what it is
//! there, with its true mode, and what the copy wrote here, so that a change to the copy by anyone else shows.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use ide_core::diag;
use serde::{Deserialize, Serialize};

use crate::list::Stat;

/// The version of the manifest's format; another one starts the copy anew.
const VERSION: u32 = 1;

/// Who a copy is of: the server as ssh's configuration resolves it, and the folder there with its links resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// `user@hostname:port` as `ssh -G` resolves the target.
    pub host: String,
    /// The absolute folder there, links resolved.
    pub folder: String,
}

impl std::fmt::Display for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.host, self.folder)
    }
}

/// A file of the copy here, as the copy wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Here {
    pub(crate) inode: u64,
    pub(crate) ctime: i64,
    pub(crate) ctime_ns: i64,
    pub(crate) size: u64,
}

impl Here {
    /// What the file at `path` is now, without following a link.
    pub(crate) fn of(path: &Path) -> Option<Here> {
        use std::os::unix::fs::MetadataExt;
        let meta = diag::unless_missing("remote copy", path, std::fs::symlink_metadata(path))?;
        Some(Here {
            inode: meta.ino(),
            ctime: meta.ctime(),
            ctime_ns: meta.ctime_nsec(),
            size: meta.size(),
        })
    }
}

/// One file of the copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub(crate) there: Stat,
    pub(crate) here: Here,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub(crate) version: u32,
    pub(crate) identity: Option<Identity>,
    pub(crate) files: BTreeMap<String, Kept>,
    /// Files left out by rule that the user asked for one by one, kept from then on.
    #[serde(default)]
    pub(crate) asked: BTreeSet<String>,
    /// The identity whose user let the workspace run programs there, Git first; another one asks again.
    #[serde(default)]
    pub(crate) runs_there: Option<Identity>,
}

impl Manifest {
    /// The manifest at `path`, or an empty one where there is none or it is of another version.
    pub(crate) fn load(path: &Path) -> Manifest {
        let read = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice::<Manifest>(&bytes).map_err(std::io::Error::other),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Manifest::default()),
            Err(error) => Err(error),
        };
        let manifest = read.unwrap_or_else(|error| {
            ide_core::diag::report("reading a remote copy's manifest", error);
            Manifest::default()
        });
        if manifest.version == VERSION {
            return manifest;
        }
        Manifest {
            version: VERSION,
            ..Manifest::default()
        }
    }

    /// Writes it to `path` as a whole.
    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        ide_core::atomic_write::write(path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_survives_saving_and_one_of_another_version_starts_anew() {
        let dir = ide_core::testing::scratch("copy-manifest");
        let path = dir.join("copy.json");
        let mut manifest = Manifest::load(&path);
        assert_eq!(manifest.version, VERSION);
        manifest.identity = Some(Identity {
            host: "u@h:22".into(),
            folder: "/srv".into(),
        });
        manifest.files.insert(
            "a".into(),
            Kept {
                there: Stat {
                    inode: 1,
                    ctime: 2,
                    ctime_ns: 0,
                    size: 3,
                    mode: 0o100_644,
                },
                here: Here {
                    inode: 4,
                    ctime: 5,
                    ctime_ns: 6,
                    size: 3,
                },
            },
        );
        manifest.save(&path).unwrap();
        assert_eq!(Manifest::load(&path), manifest);
        std::fs::write(&path, br#"{"version":99,"identity":null,"files":{}}"#).unwrap();
        assert!(Manifest::load(&path).files.is_empty());
    }
}
