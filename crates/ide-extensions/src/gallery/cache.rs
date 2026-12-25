//! The gallery's answers on this Mac, one file for each search and kind, the oldest going first.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Digest as _;

use crate::id::Digest;
use crate::kind::Kind;

/// How many answers are kept.
const KEPT: usize = 50;

#[derive(Debug)]
pub(super) struct Cache {
    folder: PathBuf,
}

/// An answer as the service gave it, so that a later version of the app may read more of it.
#[derive(Serialize, Deserialize)]
struct Kept {
    as_of: u64,
    data: Vec<Value>,
}

impl Cache {
    pub(super) fn new(folder: PathBuf) -> Cache {
        Cache { folder }
    }

    /// Keeps `data`, the answer of the time `as_of` for `words` and `kind`.
    pub(super) fn keep(&self, words: &str, kind: Option<Kind>, as_of: u64, data: &[Value]) -> io::Result<()> {
        let kept = Kept {
            as_of,
            data: data.to_vec(),
        };
        atomic_write::write_cache(&self.file(words, kind), &serde_json::to_vec(&kept)?)?;
        self.trim()
    }

    /// The answer kept for `words` and `kind` and its time; a file that does not read is as good as none.
    pub(super) fn read(&self, words: &str, kind: Option<Kind>) -> io::Result<Option<(u64, Vec<Value>)>> {
        let Some(bytes) = atomic_write::read(&self.file(words, kind))? else {
            return Ok(None);
        };
        match serde_json::from_slice::<Kept>(&bytes) {
            Ok(kept) => Ok(Some((kept.as_of, kept.data))),
            Err(error) => {
                ide_core::diag::report("extension gallery cache", error);
                Ok(None)
            }
        }
    }

    /// The name hides the words from who looks at the folder and fits any of them.
    fn file(&self, words: &str, kind: Option<Kind>) -> PathBuf {
        let mut hasher = sha2::Sha256::new();
        hasher.update(kind.map_or("", Kind::name));
        hasher.update([0]);
        hasher.update(words.to_lowercase());
        self.folder.join(format!("{}.json", Digest::of(hasher)))
    }

    fn trim(&self) -> io::Result<()> {
        let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
        for file in atomic_write::json_files(&self.folder)? {
            files.push((fs::metadata(&file)?.modified()?, file));
        }
        files.sort();
        let extra = files.len().saturating_sub(KEPT);
        for (_, file) in files.into_iter().take(extra) {
            atomic_write::remove(&file)?;
        }
        Ok(())
    }
}
