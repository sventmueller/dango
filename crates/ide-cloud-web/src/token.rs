//! The user's web auth token on the server's disk (E298, R129): one file with rights 0600 in a folder with 0700,
//! written whole, and changed under a lock, as the command that pairs and the running server both write it.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::Environment;

/// What the file holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stored {
    pub(crate) environment: Environment,
    pub(crate) token: String,
    /// When a Mac paired, in milliseconds since 1970; tells a new pairing from the token the server rotated.
    pub(crate) paired: u64,
    /// Why CloudKit no longer takes the token, once it said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) stale: Option<String>,
}

/// Whether the server can reach the user's iCloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pairing {
    /// No Mac handed it a token yet.
    Unpaired,
    /// It has a token CloudKit took last.
    Paired(Environment),
    /// CloudKit no longer takes its token, for the reason given; a Mac has to pair again.
    Stale(String),
}

impl Pairing {
    /// One word for the command line, which a Mac reads to decide whether to pair: `paired`, `unpaired` or `stale`.
    pub fn word(&self) -> &'static str {
        match self {
            Pairing::Unpaired => "unpaired",
            Pairing::Paired(_) => "paired",
            Pairing::Stale(_) => "stale",
        }
    }

    /// Whether a Mac should hand over a new token.
    pub fn wants_token(&self) -> bool {
        !matches!(self, Pairing::Paired(_))
    }
}

/// The file with the web auth token.
#[derive(Debug, Clone)]
pub struct TokenFile {
    path: PathBuf,
}

impl TokenFile {
    /// The token file at `path`, which need not exist yet.
    pub fn new(path: impl Into<PathBuf>) -> TokenFile {
        TokenFile { path: path.into() }
    }

    /// Where it lies.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stores `token` of `environment` as a Mac just fetched it, replacing whatever was there.
    pub fn pair(&self, environment: Environment, token: &str) -> io::Result<()> {
        let token = token.trim();
        if token.is_empty() {
            return Err(io::Error::other("the web auth token is empty"));
        }
        let _lock = self.lock()?;
        self.write(&Stored {
            environment,
            token: token.to_owned(),
            paired: now_ms(),
            stale: None,
        })
    }

    /// Where the pairing stands, as the file says.
    pub fn pairing(&self) -> Pairing {
        match self.read() {
            Ok(Some(Stored { stale: Some(why), .. })) => Pairing::Stale(why),
            Ok(Some(stored)) => Pairing::Paired(stored.environment),
            Ok(None) => Pairing::Unpaired,
            Err(error) => Pairing::Stale(error.to_string()),
        }
    }

    /// The token to send, `None` without one CloudKit still takes.
    pub(crate) fn current(&self) -> Option<Stored> {
        self.read().ok().flatten().filter(|stored| stored.stale.is_none())
    }

    /// Replaces the token of pairing `paired` with `token`, which CloudKit returned; a newer pairing is kept.
    pub(crate) fn rotate(&self, paired: u64, token: &str) -> io::Result<()> {
        self.change(paired, |stored| stored.token = token.to_owned())
    }

    /// Notes that CloudKit no longer takes the token of pairing `paired`, for `why`; a newer pairing is kept.
    pub(crate) fn mark_stale(&self, paired: u64, why: &str) -> io::Result<()> {
        self.change(paired, |stored| stored.stale = Some(why.to_owned()))
    }

    fn change(&self, paired: u64, change: impl FnOnce(&mut Stored)) -> io::Result<()> {
        let _lock = self.lock()?;
        let Some(mut stored) = self.read()? else {
            return Ok(());
        };
        if stored.paired != paired {
            return Ok(());
        }
        change(&mut stored);
        self.write(&stored)
    }

    fn read(&self) -> io::Result<Option<Stored>> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Writes `stored` into a new file with rights 0600 that then takes the old one's place.
    fn write(&self, stored: &Stored) -> io::Result<()> {
        let dir = self.dir();
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        let scratch = dir.join(format!(".web-token-{}", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&scratch)?;
        let written = serde_json::to_vec(stored)
            .map_err(io::Error::other)
            .and_then(|bytes| file.write_all(&bytes))
            .and_then(|()| file.sync_all())
            .and_then(|()| std::fs::rename(&scratch, &self.path));
        if written.is_err() {
            let _ = std::fs::remove_file(&scratch);
        }
        written
    }

    fn dir(&self) -> &Path {
        match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        }
    }

    fn lock(&self) -> io::Result<File> {
        let dir = self.dir();
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(dir.join(".web-token.lock"))?;
        lock.lock()?;
        Ok(lock)
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn scratch(name: &str) -> TokenFile {
        let dir = std::env::temp_dir().join(format!("ide-cloud-web-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        TokenFile::new(dir.join("cloud").join("web-token.json"))
    }

    #[test]
    fn a_paired_token_lies_in_a_file_only_its_owner_reads() {
        let file = scratch("rights");
        assert_eq!(file.pairing(), Pairing::Unpaired);
        file.pair(Environment::Production, " token\n").unwrap();
        assert_eq!(file.pairing(), Pairing::Paired(Environment::Production));
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(file.path()), 0o600);
        assert_eq!(mode(file.dir()), 0o700);
        assert_eq!(file.current().map(|stored| stored.token).as_deref(), Some("token"));
        assert!(file.pair(Environment::Production, "  ").is_err());
        std::fs::remove_dir_all(file.dir()).unwrap();
    }

    #[test]
    fn a_rotated_token_replaces_its_pairing_but_never_a_newer_one() {
        let file = scratch("rotate");
        file.pair(Environment::Development, "first").unwrap();
        let paired = file.current().unwrap().paired;
        file.rotate(paired, "second").unwrap();
        assert_eq!(file.current().unwrap().token, "second");
        file.rotate(paired + 1, "foreign").unwrap();
        assert_eq!(file.current().unwrap().token, "second");
        std::fs::remove_dir_all(file.dir()).unwrap();
    }

    #[test]
    fn a_stale_token_asks_for_a_new_pairing_which_clears_it() {
        let file = scratch("stale");
        file.pair(Environment::Production, "old").unwrap();
        let paired = file.current().unwrap().paired;
        file.mark_stale(paired, "AUTHENTICATION_FAILED").unwrap();
        assert_eq!(file.pairing(), Pairing::Stale("AUTHENTICATION_FAILED".into()));
        assert!(file.pairing().wants_token());
        assert_eq!(file.pairing().word(), "stale");
        assert!(file.current().is_none());
        file.pair(Environment::Production, "new").unwrap();
        assert!(!file.pairing().wants_token());
        std::fs::remove_dir_all(file.dir()).unwrap();
    }
}
