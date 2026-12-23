//! The files Quick Open finds below a folder: one walk with the project's ignore rules that stops at a bound, kept for
//! a folder a watcher follows until the watcher sees a file come or go there. The file system's root and the home
//! folder are refused, as no project and a walk through all of the user's files.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use ide_core::{Cancel, LockRepairing};
use ignore::IncrementalIgnore;

use crate::changes::{FileChange, WatchEvent};
use crate::rules;

/// The most entries, files and folders, one walk visits; what lies beyond them is not found.
pub const MOST_ENTRIES: usize = 200_000;

/// The files below a folder relative to it, sorted.
pub type Files = Arc<[PathBuf]>;

/// Finder's per-folder view settings, which come and go without being project files.
const FINDER_STORE: &str = ".DS_Store";

struct Kept {
    /// The folders the running watchers follow, once for each watcher.
    watched: Vec<PathBuf>,
    /// The walks kept, by their folder with links resolved.
    walks: Vec<(PathBuf, Files)>,
    /// The walks that run: a number of their own, their folder and whether a change made them stale.
    running: Vec<(u64, PathBuf, bool)>,
    next: u64,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept {
    watched: Vec::new(),
    walks: Vec::new(),
    running: Vec::new(),
    next: 0,
});

/// The walks kept; after a panic halfway through dropping the stale ones, none is trusted any more.
fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock_repairing("quick open walks", |kept| {
        kept.walks.clear();
        for (_, _, stale) in &mut kept.running {
            *stale = true;
        }
    })
}

/// The files below `root` that its ignore rules let through, relative to it; `None` for `/` and the home folder or
/// one that cannot be found. Blocks; run it on a worker thread.
pub fn files(root: &Path, cancel: &Cancel) -> Option<Files> {
    let root = root.canonicalize().ok()?;
    if is_too_wide(&root) {
        return None;
    }
    let walk = {
        let mut kept = kept();
        if let Some((_, files)) = kept.walks.iter().find(|(at, _)| *at == root) {
            return Some(files.clone());
        }
        kept.next += 1;
        let walk = kept.next;
        kept.running.push((walk, root.clone(), false));
        walk
    };
    let files: Files = walk_files(&root, cancel, MOST_ENTRIES).into();
    let mut kept = kept();
    let stale = match kept.running.iter().position(|(id, ..)| *id == walk) {
        Some(at) => kept.running.swap_remove(at).2,
        None => true,
    };
    let followed = kept.watched.iter().any(|watched| root.starts_with(watched));
    if !stale && followed && !cancel.is_cancelled() {
        kept.walks.retain(|(at, _)| *at != root);
        kept.walks.push((root, files.clone()));
    }
    Some(files)
}

fn walk_files(root: &Path, cancel: &Cancel, most: usize) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in rules::walker(root, root, true).build().take(most) {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if entry.file_type().is_some_and(|kind| {
            kind.is_file() || (kind.is_symlink() && std::fs::metadata(path).is_ok_and(|meta| meta.is_file()))
        }) && entry.file_name() != FINDER_STORE
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(relative.to_path_buf());
        }
    }
    files.sort_unstable();
    files
}

/// A watcher follows `root` from now on, with links resolved.
pub(crate) fn watch(root: &Path) {
    kept().watched.push(root.to_path_buf());
}

/// A watcher of `root` stopped; the walks no other watcher follows go, as nothing tells when they become stale.
pub(crate) fn unwatch(root: &Path) {
    let mut kept = kept();
    if let Some(at) = kept.watched.iter().position(|watched| watched == root) {
        kept.watched.swap_remove(at);
    }
    let Kept { watched, walks, .. } = &mut *kept;
    walks.retain(|(at, _)| watched.iter().any(|watched| at.starts_with(watched)));
}

/// What the watcher of `watched` saw: the walks below it that a file which came or went makes stale are dropped.
/// `rules` are the ignore rules of `watched`, built once they are needed and dropped when they changed.
pub(crate) fn saw(watched: &Path, event: &WatchEvent, rules: &mut Option<IncrementalIgnore>) {
    let mut kept = kept();
    let below = |root: &Path| root.starts_with(watched);
    if !kept.walks.iter().any(|(root, _)| below(root)) && !kept.running.iter().any(|(_, root, _)| below(root)) {
        return;
    }
    let changes = match event {
        WatchEvent::Changed(changes) if !changes.rules_changed && changes.files.len() < crate::changes::MAX_FILES => {
            changes
        }
        _ => {
            *rules = None;
            return kept.drop_where(|root, _| below(root));
        }
    };
    let rules = rules.get_or_insert_with(|| rules::matcher(watched));
    let came = changes
        .files
        .iter()
        .filter(|(_, change)| **change == FileChange::Created)
        .map(|(path, _)| (path, false))
        .chain(changes.subtrees.iter().map(|path| (path, true)));
    for (path, folder) in came {
        let skipped = path.file_name().is_some_and(|name| name == FINDER_STORE)
            || path
                .strip_prefix(watched)
                .is_ok_and(|relative| rules.matched(relative, folder).is_ignore());
        if !skipped {
            kept.drop_where(|root, files| {
                path.strip_prefix(root).is_ok_and(|relative| {
                    folder || files.is_none_or(|files| files.binary_search_by(|f| f.as_path().cmp(relative)).is_err())
                })
            });
        }
    }
    let went = changes
        .files
        .iter()
        .filter(|(_, change)| **change == FileChange::Deleted);
    for (path, _) in went {
        kept.drop_where(|root, files| {
            path.strip_prefix(root)
                .is_ok_and(|relative| files.is_none_or(|files| holds(files, relative)))
        });
    }
}

/// Whether `files` hold `relative` or something below it.
fn holds(files: &[PathBuf], relative: &Path) -> bool {
    let at = files.partition_point(|file| file.as_path() < relative);
    files.get(at).is_some_and(|file| file.starts_with(relative))
}

impl Kept {
    /// Drops the kept walks and spoils the running ones whose folder and files, unknown for a running walk, `stale`
    /// finds stale.
    fn drop_where(&mut self, stale: impl Fn(&Path, Option<&[PathBuf]>) -> bool) {
        self.walks.retain(|(root, files)| !stale(root, Some(files)));
        for (_, root, spoilt) in &mut self.running {
            *spoilt |= stale(root, None);
        }
    }
}

/// Whether `root`, with links resolved, is `/` or the home folder.
pub(crate) fn is_too_wide(root: &Path) -> bool {
    let home = ide_core::home();
    let home = home.canonicalize().unwrap_or(home);
    root.parent().is_none() || root == home
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::changes::Changes;
    use crate::testing::{scratch, write};

    /// Held by the tests that keep a walk, as the repair after a panic drops every kept walk.
    static ALONE: Mutex<()> = Mutex::new(());

    fn alone() -> MutexGuard<'static, ()> {
        ALONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn the_walk_applies_ignore_rules_and_refuses_the_home_folder() {
        let root = scratch("file-index");
        write(root.path(), ".gitignore", "build/\n");
        write(root.path(), "src/main.rs", "");
        write(root.path(), "build/output.txt", "");
        write(root.path(), ".DS_Store", "");
        let cancel = Cancel::new();
        let files = files(root.path(), &cancel).unwrap();
        assert_eq!(*files, [PathBuf::from(".gitignore"), PathBuf::from("src/main.rs")]);
        assert!(super::files(&ide_core::home(), &cancel).is_none());
        assert!(super::files(Path::new("/"), &cancel).is_none());
        cancel.cancel();
        assert!(walk_files(root.path(), &cancel, MOST_ENTRIES).is_empty());
    }

    #[test]
    fn a_panic_halfway_through_dropping_stale_walks_drops_them_all() {
        let _alone = alone();
        let root = scratch("file-index-repair");
        write(root.path(), "a.rs", "");
        let cancel = Cancel::new();
        watch(root.path());
        let kept = files(root.path(), &cancel).unwrap();
        let _ = std::thread::spawn(|| {
            let _kept = KEPT.lock();
            panic!("halfway through dropping stale walks");
        })
        .join();
        assert!(!Arc::ptr_eq(&kept, &files(root.path(), &cancel).unwrap()));
        assert!(!KEPT.is_poisoned());
        unwatch(root.path());
    }

    #[test]
    fn a_walk_stops_at_its_bound() {
        let root = scratch("file-index-bound");
        for n in 0..20 {
            write(root.path(), &format!("{n}.txt"), "");
        }
        assert_eq!(walk_files(root.path(), &Cancel::new(), 100).len(), 20);
        assert!(walk_files(root.path(), &Cancel::new(), 5).len() < 5);
    }

    /// A report of the watcher of `root` naming `files` as changed so.
    fn report(root: &Path, files: &[(&str, FileChange)], subtrees: &[&str]) -> WatchEvent {
        WatchEvent::Changed(Changes {
            files: files
                .iter()
                .map(|(path, change)| (root.join(path), *change))
                .collect::<BTreeMap<_, _>>(),
            subtrees: subtrees.iter().map(|path| root.join(path)).collect::<BTreeSet<_>>(),
            ..Changes::default()
        })
    }

    #[test]
    fn a_followed_walk_is_kept_until_a_file_it_would_list_comes_or_goes() {
        let _alone = alone();
        let root = scratch("file-index-kept");
        write(root.path(), ".gitignore", "target/\n");
        write(root.path(), "src/main.rs", "");
        let cancel = Cancel::new();
        let first = files(root.path(), &cancel).unwrap();
        assert!(
            !Arc::ptr_eq(&first, &files(root.path(), &cancel).unwrap()),
            "kept only while a watcher follows it"
        );
        watch(root.path());
        let kept = files(root.path(), &cancel).unwrap();
        assert!(Arc::ptr_eq(&kept, &files(root.path(), &cancel).unwrap()));
        let mut rules = None;
        let quiet = [
            report(root.path(), &[("src/main.rs", FileChange::Changed)], &[]),
            report(root.path(), &[("src/main.rs", FileChange::Created)], &[]),
            report(root.path(), &[("target/debug/app", FileChange::Created)], &["target"]),
            report(root.path(), &[("src/gone.rs", FileChange::Deleted)], &[]),
            report(root.path(), &[(".DS_Store", FileChange::Created)], &[]),
        ];
        for event in &quiet {
            saw(root.path(), event, &mut rules);
            assert!(Arc::ptr_eq(&kept, &files(root.path(), &cancel).unwrap()), "{event:?}");
        }
        for event in [
            report(root.path(), &[("src/lib.rs", FileChange::Created)], &[]),
            report(root.path(), &[("src", FileChange::Deleted)], &[]),
            report(root.path(), &[], &["docs"]),
            WatchEvent::Rescan(crate::RescanReason::Dropped),
        ] {
            let before = files(root.path(), &cancel).unwrap();
            saw(root.path(), &event, &mut rules);
            assert!(
                !Arc::ptr_eq(&before, &files(root.path(), &cancel).unwrap()),
                "{event:?}"
            );
        }
        let before = files(root.path(), &cancel).unwrap();
        unwatch(root.path());
        assert!(!Arc::ptr_eq(&before, &files(root.path(), &cancel).unwrap()));
    }
}
