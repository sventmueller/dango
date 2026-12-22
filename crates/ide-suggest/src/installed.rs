//! What a command word runs, for the colours (F92): the programs in the folders of the shell's `PATH`, and whether a
//! path leads to a folder or a program. Both are looked at on the suggestions' pool and kept, so the main thread
//! answers from memory; what was found is looked at again after a few seconds, so a program installed meanwhile
//! counts soon. A program is only looked for, never started (E16).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;

use crate::disk;
use crate::folders::Folders;

/// How long what was found holds before it is looked at again.
const CHECKED_FOR: Duration = Duration::from_secs(5);

/// The most paths whose answer is kept.
const MOST_PATHS: usize = 256;

static PROGRAMS: Folders = Folders::new(|entry| {
    let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
    (!folder && disk::is_executable(&entry.path())).then_some(false)
});

/// Whether each path looked at leads to a folder or a program, and when it was looked at.
static PATHS: Mutex<BTreeMap<PathBuf, (Instant, bool)>> = Mutex::new(BTreeMap::new());

/// The folders and paths the pool is looking at, each asked for once.
static ASKED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Has the pool run `look` for `path` unless it already does.
fn ask(path: &Path, look: fn(&Path)) {
    let mut asked = ASKED.lock_ignoring_poison();
    if !asked.insert(path.to_path_buf()) {
        return;
    }
    let looked_at = path.to_path_buf();
    let submitted = crate::delayed::submit(Box::new(move || {
        look(&looked_at);
        ASKED.lock_ignoring_poison().remove(&looked_at);
    }));
    if !submitted {
        asked.remove(path);
    }
}

/// Whether the folder `dir` holds a program called `name`; none before the pool listed it, which this asks for.
pub(crate) fn in_folder(dir: &Path, name: &str) -> Option<bool> {
    let kept = PROGRAMS.kept(dir);
    if kept.as_ref().is_none_or(|(looked, _)| looked.elapsed() >= CHECKED_FOR) {
        ask(dir, |dir| {
            PROGRAMS.list(dir);
        });
    }
    kept.map(|(_, listing)| listing.get(name).is_some())
}

/// Whether `path` leads to a folder, which zsh's `AUTO_CD` enters, or to a program; none before the pool looked,
/// which this asks for.
pub(crate) fn runs(path: &Path) -> Option<bool> {
    let kept = PATHS.lock_ignoring_poison().get(path).copied();
    if kept.is_none_or(|(looked, _)| looked.elapsed() >= CHECKED_FOR) {
        ask(path, |path| {
            let runs = disk::metadata(path).is_ok_and(|meta| meta.is_dir()) || disk::is_executable(path);
            let mut paths = PATHS.lock_ignoring_poison();
            paths.insert(path.to_path_buf(), (Instant::now(), runs));
            if paths.len() > MOST_PATHS
                && let Some(oldest) = paths
                    .iter()
                    .min_by_key(|(_, (looked, _))| *looked)
                    .map(|(p, _)| p.clone())
            {
                paths.remove(&oldest);
            }
        });
    }
    kept.map(|(_, runs)| runs)
}
