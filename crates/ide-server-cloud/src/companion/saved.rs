//! The thread records of sessions read from their transcripts, each as last built.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use ide_core::LockRepairing;
use ide_core::diag::unless_missing;

/// The thread record of each such session as last built, by the session's id.
#[derive(Default)]
pub(crate) struct Saved {
    built: Mutex<HashMap<String, Built>>,
}

struct Built {
    transcript: Stamp,
    json: String,
}

/// A transcript as it was read: where it lies, its length and its time of change.
#[derive(PartialEq, Eq)]
struct Stamp {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
}

impl Stamp {
    fn of(path: PathBuf) -> Option<Stamp> {
        let meta = unless_missing("looking at a transcript", &path, std::fs::metadata(&path))?;
        Some(Stamp {
            len: meta.len(),
            modified: unless_missing("looking at a transcript", &path, meta.modified())?,
            path,
        })
    }
}

impl Saved {
    /// The record of `session` that `build` makes of the transcript at `path`, made anew only once that changed.
    pub(crate) fn built(
        &self,
        session: &str,
        path: PathBuf,
        build: impl FnOnce(&Path) -> Option<String>,
    ) -> Option<String> {
        let stamp = Stamp::of(path)?;
        if let Some(built) = self.built.lock_or_reset("saved thread records").get(session)
            && built.transcript == stamp
        {
            return Some(built.json.clone());
        }
        let json = build(&stamp.path)?;
        self.built.lock_or_reset("saved thread records").insert(
            session.to_owned(),
            Built {
                transcript: stamp,
                json: json.clone(),
            },
        );
        Some(json)
    }

    /// Forgets the records of the sessions `keep` does not name.
    pub(crate) fn retain(&self, keep: impl Fn(&str) -> bool) {
        self.built
            .lock_or_reset("saved thread records")
            .retain(|session, _| keep(session));
    }
}
