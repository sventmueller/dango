//! A thread's conversation on disk, so it can be resumed: the messages as the providers see them, the title, the
//! model and the tokens spent. The cards are rebuilt from the messages.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ide_core::LockIgnoringPoison;

use serde::{Deserialize, Serialize};

use crate::conversation::Message;

/// The format's version; a file of another one is not read.
const VERSION: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    pub(crate) version: u32,
    pub(crate) title: String,
    /// The endpoint it talked to, by id.
    pub endpoint: String,
    /// The model it used last.
    pub model: String,
    pub(crate) messages: Vec<Message>,
    pub(crate) totals: Totals,
    /// The same, by model.
    #[serde(default)]
    pub(crate) by_model: BTreeMap<String, Totals>,
}

/// Why a stored thread could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The session was started without a store.
    NoStore,
    /// The file could not be read or is not a stored thread; the system's or the parser's words.
    Unreadable(String),
    /// The file was written in another version of the format.
    Version(u32),
}

/// Tokens and cost of a thread so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Totals {
    /// Input tokens neither read from nor written to the cache.
    pub(crate) input: u64,
    pub(crate) output: u64,
    pub(crate) cache_read: u64,
    pub(crate) cache_write: u64,
    /// What it cost, as far as the prices are known.
    pub(crate) cost_usd: Option<f64>,
}

pub fn load(path: &Path) -> Result<Stored, LoadError> {
    let text = std::fs::read_to_string(path).map_err(|e| LoadError::Unreadable(e.to_string()))?;
    let stored: Stored = serde_json::from_str(&text).map_err(|e| LoadError::Unreadable(e.to_string()))?;
    if stored.version != VERSION {
        return Err(LoadError::Version(stored.version));
    }
    Ok(stored)
}

#[derive(Debug)]
pub(crate) enum SaveError {
    /// It could not be written as JSON.
    Encode(serde_json::Error),
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Encode(error) => write!(f, "the thread could not be written: {error}"),
            SaveError::Io { path, error } => write!(f, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SaveError::Encode(error) => Some(error),
            SaveError::Io { error, .. } => Some(error),
        }
    }
}

/// The file a conversation is kept in, shared with the session that takes the conversation over: one write at a time,
/// each of what the conversation is as its write begins, so no write that hung puts an older one back.
pub(crate) struct Store {
    path: PathBuf,
    writing: Mutex<()>,
}

impl Store {
    pub(crate) fn new(path: PathBuf) -> Store {
        Store {
            path,
            writing: Mutex::new(()),
        }
    }

    /// Writes what `take` gives once the write before is done; whether it gave anything.
    pub(crate) fn keep(&self, take: impl FnOnce() -> Option<Stored>) -> Result<bool, SaveError> {
        let _one_at_a_time = self.writing.lock_ignoring_poison();
        match take() {
            Some(stored) => save(&self.path, stored).map(|()| true),
            None => Ok(false),
        }
    }
}

/// Writes `stored` to `path` whole, with `ide_core::atomic_write`.
fn save(path: &Path, mut stored: Stored) -> Result<(), SaveError> {
    stored.version = VERSION;
    let text = serde_json::to_vec(&stored).map_err(SaveError::Encode)?;
    ide_core::atomic_write::write(path, &text).map_err(|error| SaveError::Io {
        path: path.to_path_buf(),
        error,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_write_that_hangs_holds_up_the_next_one_instead_of_replacing_it() {
        let dir = ide_core::testing::scratch("agent-store-order");
        let path = dir.join("t.json");
        let store = Store::new(path.clone());
        let titled = |title: &str| Stored {
            title: title.into(),
            ..Stored::default()
        };
        let (entered, enters) = channel();
        let (release, released) = channel::<()>();
        let (done, ends) = channel();
        std::thread::scope(|scope| {
            let store = &store;
            scope.spawn(move || {
                store.keep(|| {
                    entered.send(()).unwrap();
                    released.recv().unwrap();
                    Some(titled("old"))
                })
            });
            enters.recv().unwrap();
            scope.spawn(move || {
                store.keep(|| Some(titled("new"))).unwrap();
                done.send(()).unwrap();
            });
            assert!(ends.recv_timeout(Duration::from_millis(50)).is_err(), "it waits");
            release.send(()).unwrap();
        });
        assert_eq!(load(&path).unwrap().title, "new");
        assert!(!store.keep(|| None).unwrap());
    }

    #[test]
    fn a_thread_is_read_back_as_it_was_written_and_a_foreign_version_is_refused() {
        let dir = ide_core::testing::scratch("agent-store");
        let path = dir.join("t.json");
        let stored = Stored {
            title: "Fix the build".into(),
            endpoint: "anthropic".into(),
            model: "claude-opus-5-5".into(),
            messages: vec![Message::user("hi")],
            totals: Totals {
                input: 3,
                cost_usd: Some(0.5),
                ..Totals::default()
            },
            ..Stored::default()
        };
        save(&path, stored).unwrap();
        let read = load(&path).unwrap();
        assert_eq!(
            (read.title.as_str(), read.messages.len(), read.totals.cost_usd),
            ("Fix the build", 1, Some(0.5))
        );
        std::fs::write(
            &path,
            r#"{"version": 9, "title": "", "endpoint": "", "model": "", "messages": [], "totals": {}}"#,
        )
        .unwrap();
        assert_eq!(load(&path), Err(LoadError::Version(9)));
    }
}
