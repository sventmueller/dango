//! Folders listed by the delayed stage and kept until their modification time says they changed, so the instant
//! stage answers from memory: the names in a folder for paths, the programs in the shell's `PATH` for the colours.

use std::collections::BTreeMap;
use std::fs::DirEntry;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use term_base::LockIgnoringPoison;

use crate::disk;

/// The most folders kept; the least recently looked at goes first.
const MOST_FOLDERS: usize = 64;

/// How long after a folder's last change a listing may still miss one, as some file systems keep the time in whole
/// seconds or two (FAT).
const COARSEST_TIME: Duration = Duration::from_secs(2);

/// The names in one folder, sorted, each with what `Folders` keeps of it.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    pub(crate) names: Vec<(String, bool)>,
    modified: Option<SystemTime>,
    listed: Option<SystemTime>,
}

impl Listing {
    /// What was kept of `name`, if it is in the folder.
    pub(crate) fn get(&self, name: &str) -> Option<bool> {
        self.names
            .binary_search_by(|(kept, _)| kept.as_str().cmp(name))
            .ok()
            .map(|at| self.names[at].1)
    }

    /// The names starting with `start`.
    pub(crate) fn starting(&self, start: &str) -> &[(String, bool)] {
        let from = self.names.partition_point(|(name, _)| name.as_str() < start);
        let to = from + self.names[from..].partition_point(|(name, _)| name.starts_with(start));
        &self.names[from..to]
    }

    /// Whether this listing still holds for a folder last changed at `modified`.
    fn holds(&self, modified: Option<SystemTime>) -> bool {
        let settled = |listed: SystemTime, changed: SystemTime| {
            listed.duration_since(changed).is_ok_and(|after| after >= COARSEST_TIME)
        };
        self.modified == modified
            && match (self.listed, modified) {
                (Some(listed), Some(changed)) => settled(listed, changed),
                (_, None) => true,
                (None, Some(_)) => false,
            }
    }
}

/// Listed folders, each with when it was last looked at.
pub(crate) struct Folders {
    /// What an entry is kept as, or `None` to leave it out.
    keep: fn(&DirEntry) -> Option<bool>,
    kept: Mutex<BTreeMap<PathBuf, (Instant, Arc<Listing>)>>,
}

impl Folders {
    pub(crate) const fn new(keep: fn(&DirEntry) -> Option<bool>) -> Folders {
        Folders {
            keep,
            kept: Mutex::new(BTreeMap::new()),
        }
    }

    /// What was kept of `dir` and when it was last looked at, without touching the disk; none before it was listed.
    pub(crate) fn kept(&self, dir: &Path) -> Option<(Instant, Arc<Listing>)> {
        self.kept.lock_ignoring_poison().get(dir).cloned()
    }

    /// The names in `dir`, listed anew unless its modification time says those kept are still the same; a folder
    /// that cannot be read has none. For the delayed stage, as it touches the disk.
    pub(crate) fn list(&self, dir: &Path) -> Arc<Listing> {
        let modified = disk::metadata(dir).ok().and_then(|meta| meta.modified().ok());
        let listing = match self.kept(dir) {
            Some((_, kept)) if kept.holds(modified) => kept,
            _ => Arc::new(self.read(dir, modified)),
        };
        let mut kept = self.kept.lock_ignoring_poison();
        kept.insert(dir.to_path_buf(), (Instant::now(), listing.clone()));
        if kept.len() > MOST_FOLDERS
            && let Some(oldest) = kept
                .iter()
                .min_by_key(|(_, (looked, _))| *looked)
                .map(|(dir, _)| dir.clone())
        {
            kept.remove(&oldest);
        }
        listing
    }

    fn read(&self, dir: &Path, modified: Option<SystemTime>) -> Listing {
        let listed = SystemTime::now();
        let Ok(entries) = disk::read_dir(dir) else {
            return Listing {
                modified,
                listed: Some(listed),
                ..Listing::default()
            };
        };
        let mut names: Vec<(String, bool)> = entries
            .flatten()
            .filter_map(|entry| {
                let kept = (self.keep)(&entry)?;
                Some((entry.file_name().to_string_lossy().into_owned(), kept))
            })
            .collect();
        names.sort_by(|a, b| a.0.cmp(&b.0));
        names.dedup_by(|a, b| a.0 == b.0);
        Listing {
            names,
            modified,
            listed: Some(listed),
        }
    }
}

/// Whether `entry` leads to a folder, through a symbolic link too.
pub(crate) fn leads_to_folder(entry: &DirEntry) -> bool {
    match entry.file_type() {
        Ok(kind) if !kind.is_symlink() => kind.is_dir(),
        _ => disk::metadata(&entry.path()).is_ok_and(|meta| meta.is_dir()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static NAMES: Folders = Folders::new(|entry| Some(leads_to_folder(entry)));

    #[test]
    fn a_folder_is_listed_again_once_it_changed() {
        let dir = term_base::testing::scratch("suggest-folders");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "").unwrap();
        std::os::unix::fs::symlink(dir.join("sub"), dir.join("link")).unwrap();
        assert!(NAMES.kept(&dir).is_none(), "nothing before the first listing");
        let first = NAMES.list(&dir);
        assert_eq!(first.get("sub"), Some(true));
        assert_eq!(first.get("link"), Some(true), "a link to a folder leads to one");
        assert_eq!(first.get("a.txt"), Some(false));
        assert_eq!(first.starting("a").len(), 1);
        std::fs::write(dir.join("b.txt"), "").unwrap();
        assert!(NAMES.kept(&dir).unwrap().1.get("b.txt").is_none(), "memory alone");
        assert_eq!(
            NAMES.list(&dir).get("b.txt"),
            Some(false),
            "listed again, as it changed"
        );
        assert!(NAMES.list(&dir.join("missing")).names.is_empty());
    }

    #[test]
    fn a_listing_holds_only_while_the_time_says_nothing_changed_since() {
        let changed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let listing = |listed: u64| Listing {
            modified: Some(changed),
            listed: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(listed)),
            ..Listing::default()
        };
        assert!(listing(1_010).holds(Some(changed)));
        assert!(
            !listing(1_000).holds(Some(changed)),
            "a change in the same second may be missed"
        );
        assert!(!listing(1_010).holds(Some(changed + Duration::from_secs(1))));
        assert!(!listing(1_010).holds(None), "the folder is gone");
    }
}
