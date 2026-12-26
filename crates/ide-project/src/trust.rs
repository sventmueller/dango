//! The folders the user trusts to run what they control, such as git hooks, language servers from the project and
//! agent hooks: a folder is trusted when it or a folder above it is, unless that folder is [`too_broad`].

use ide_core::LockIgnoringPoison;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::by_stamp::ByStamp;

/// The file in the data folder.
const FILE: &str = "trust.json";

/// Where a damaged file is moved before a new one replaces it.
const DAMAGED: &str = "trust.damaged.json";

const VERSION: u64 = 1;

const READING: &str = "reading which folders are trusted";

/// Keeps two windows that trust folders at the same moment from losing one of the two.
static WRITING: Mutex<()> = Mutex::new(());

/// The trusted folders as last read, by trust file: the main thread asks on every caret rest and every redraw of some
/// views. Answers are not kept, since a link on the way to a folder or a root can change without the file changing.
static ROOTS: ByStamp<(), Arc<[PathBuf]>> = ByStamp::new();

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    version: u64,
    roots: Vec<PathBuf>,
}

/// The trusted folders, read from disk on every question so all windows agree.
#[derive(Debug, Clone)]
pub struct TrustStore {
    file: PathBuf,
    home: PathBuf,
    /// The folders of remote workspaces on this Mac, which nothing on this Mac may run in.
    remote: PathBuf,
}

enum Read {
    Missing,
    Found(Stored),
    Damaged,
    /// The file is there but cannot be read, so what it holds is unknown.
    Unreadable(io::Error),
}

impl TrustStore {
    /// The store in the app's data folder.
    pub fn open() -> TrustStore {
        TrustStore {
            remote: ide_core::paths::cache_dir().join("remote"),
            ..TrustStore::in_dir(&ide_core::paths::data_dir(), &ide_core::paths::home())
        }
    }

    /// The store in `dir` for the home folder `home`, for tests.
    pub(crate) fn in_dir(dir: &Path, home: &Path) -> TrustStore {
        TrustStore {
            file: dir.join(FILE),
            home: canonical(home),
            remote: dir.join("remote"),
        }
    }

    /// Whether `folder` or a folder above it is trusted, as `folder` and the trusted folders resolve on disk now;
    /// nothing is while the file cannot be read or a path does not resolve unambiguously.
    pub fn is_trusted(&self, folder: &Path) -> bool {
        let roots = self.roots();
        if roots.is_empty() {
            return false;
        }
        let Some(folder) = resolve(folder) else {
            return false;
        };
        if self.is_remote(&folder) {
            return false;
        }
        // Those that lie above the folder as they are spelled come first, so that a root on a volume that hangs does
        // not hold up the answer for a folder elsewhere.
        let (above, others): (Vec<_>, Vec<_>) = roots.iter().partition(|root| folder.starts_with(root));
        (above.into_iter().chain(others))
            .filter_map(|root| resolve(root))
            // Older versions stored such folders; they hold whatever lands in them, so they no longer count.
            .any(|root| !too_broad(&root, &self.home) && folder.starts_with(root))
    }

    /// Whether `folder` holds too much to trust as a whole, so [`TrustStore::trust`] refuses it.
    pub fn refuses(&self, folder: &Path) -> bool {
        resolve(folder).is_none_or(|folder| too_broad(&folder, &self.home) || self.is_remote(&folder))
    }

    /// Whether the resolved `folder` stands for a remote workspace, whose programs run on the other machine only.
    fn is_remote(&self, folder: &Path) -> bool {
        resolve(&self.remote).is_none_or(|remote| folder.starts_with(&remote) || remote.starts_with(folder))
    }

    /// Trusts `folder` and everything below it; refuses a folder that is [`too_broad`].
    pub fn trust(&self, folder: &Path) -> io::Result<()> {
        let folder = resolve(folder).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} does not resolve to one folder", folder.display()),
            )
        })?;
        folder
            .to_str()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path is not UTF-8"))?;
        if too_broad(&folder, &self.home) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} holds too much to trust as a whole", folder.display()),
            ));
        }
        if self.is_remote(&folder) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "{} is a remote workspace's, which runs nothing on this Mac",
                    folder.display()
                ),
            ));
        }
        self.change(|roots| {
            if roots.iter().any(|root| canonical(root) == folder) {
                return false;
            }
            roots.push(folder.clone());
            roots.sort();
            true
        })
    }

    /// Stops trusting `folder` itself; whether it was trusted. A folder above it may still be.
    pub fn revoke(&self, folder: &Path) -> io::Result<bool> {
        let folder = canonical(folder);
        let mut removed = false;
        self.change(|roots| {
            let before = roots.len();
            roots.retain(|root| canonical(root) != folder);
            removed = roots.len() != before;
            removed
        })?;
        Ok(removed)
    }

    /// The folders trusted with everything below them, in the order of their paths.
    #[cfg(test)]
    pub(crate) fn list(&self) -> Vec<PathBuf> {
        self.roots().to_vec()
    }

    fn roots(&self) -> Arc<[PathBuf]> {
        ROOTS
            .try_get(&self.file, (), || match self.read() {
                Read::Found(stored) => Ok(Arc::from(stored.roots)),
                Read::Missing => Ok(Arc::from([])),
                Read::Damaged => {
                    ide_core::diag::report(READING, format!("{} is damaged", self.file.display()));
                    Ok(Arc::from([]))
                }
                Read::Unreadable(error) => Err(error),
            })
            .unwrap_or_else(|error| {
                ide_core::diag::report(READING, format!("{}: {error}", self.file.display()));
                Arc::from([])
            })
    }

    fn read(&self) -> Read {
        match std::fs::read(&self.file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Read::Missing,
            Err(error) => Read::Unreadable(error),
            Ok(bytes) => serde_json::from_slice(&bytes).map_or(Read::Damaged, Read::Found),
        }
    }

    /// Applies `edit` to the stored folders and writes them if it reports a change.
    fn change(&self, edit: impl FnOnce(&mut Vec<PathBuf>) -> bool) -> io::Result<()> {
        let _writing = WRITING.lock_ignoring_poison();
        let mut stored = match self.read() {
            Read::Found(stored) if stored.version > VERSION => {
                return Err(io::Error::other(format!(
                    "{} was written by a newer version and stays as it is",
                    self.file.display()
                )));
            }
            Read::Found(stored) => stored,
            Read::Unreadable(error) => {
                return Err(io::Error::new(
                    error.kind(),
                    format!("{} cannot be read and stays as it is: {error}", self.file.display()),
                ));
            }
            Read::Missing => Stored::default(),
            Read::Damaged => {
                // Trust is only ever granted by the file, so a damaged one is kept for inspection and replaced.
                std::fs::rename(&self.file, self.file.with_file_name(DAMAGED))?;
                Stored::default()
            }
        };
        if !edit(&mut stored.roots) {
            return Ok(());
        }
        stored.version = VERSION;
        ide_core::atomic_write::write_json(&self.file, &stored)
    }
}

/// The folders in the home folder that collect files from anywhere, such as downloads and mail attachments.
const COLLECTING: [&str; 4] = ["Desktop", "Documents", "Downloads", "Library"];

/// Whether trusting `path` would trust far more than a project: the root, a folder above `home` or `home` itself, a
/// volume's root, or a folder in `home` that collects files from anywhere. Both paths are taken as they are spelled.
pub fn too_broad(path: &Path, home: &Path) -> bool {
    let Some(parent) = path.parent() else { return true };
    if home.starts_with(path) || path == Path::new("/Volumes") {
        return true;
    }
    if parent == Path::new("/Volumes") || parent == Path::new("/System/Volumes") {
        return true;
    }
    parent == home
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| COLLECTING.iter().any(|c| c.eq_ignore_ascii_case(name)))
}

/// `path` absolute, with links resolved and each name in the case it has on disk, as far as the path exists.
fn canonical(path: &Path) -> PathBuf {
    resolve(path).unwrap_or_else(|| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// `path` as [`canonical`] resolves it, or `None` if where it leads is unclear: a part that exists but cannot be
/// resolved, such as a dangling link or an unreadable folder, or a `..` after the part that exists.
fn resolve(path: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(path).ok()?;
    let mut existing = absolute.as_path();
    let mut missing = Vec::new();
    loop {
        match existing.canonicalize() {
            Ok(real) => return Some(missing.iter().rev().fold(real, |path, name| path.join(name))),
            Err(error) if error.kind() != io::ErrorKind::NotFound => return None,
            Err(_) if existing.symlink_metadata().is_ok() => return None,
            Err(_) => {}
        }
        let Some(Component::Normal(name)) = existing.components().next_back() else {
            return None;
        };
        missing.push(name.to_os_string());
        existing = existing.parent()?;
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::testing::scratch;

    fn setup(name: &str) -> (TrustStore, PathBuf, ide_core::testing::Scratch) {
        let base = scratch(name);
        let projects = base.join("Projects");
        std::fs::create_dir_all(projects.join("app/src")).unwrap();
        std::fs::create_dir_all(projects.join("other")).unwrap();
        (
            TrustStore::in_dir(&base.join("data"), &base.join("home")),
            projects,
            base,
        )
    }

    #[test]
    fn a_trusted_folder_trusts_everything_below_it_and_nothing_beside_it() {
        let (store, projects, _base) = setup("trust-below");
        assert!(!store.is_trusted(&projects.join("app")));
        store.trust(&projects.join("app")).unwrap();
        assert!(store.is_trusted(&projects.join("app")));
        assert!(store.is_trusted(&projects.join("app/src")));
        assert!(store.is_trusted(&projects.join("app/src/not-yet-created")));
        assert!(!store.is_trusted(&projects.join("other")));
        assert!(!store.is_trusted(&projects.join("app-copy")));
        assert!(!store.is_trusted(&projects));
        assert_eq!(store.list(), [projects.join("app")]);
    }

    #[test]
    fn links_and_other_spellings_of_a_trusted_folder_are_trusted() {
        let (store, projects, _base) = setup("trust-spelling");
        store.trust(&projects.join("app")).unwrap();
        symlink(projects.join("app"), projects.join("alias")).unwrap();
        assert!(store.is_trusted(&projects.join("alias/src")));
        assert!(store.is_trusted(&projects.join("other/../app/./src")));
        let shouted = projects.parent().unwrap().join("PROJECTS/APP");
        if shouted.exists() {
            assert!(
                store.is_trusted(&shouted),
                "the volume ignores case, so the folder is the same"
            );
        } else {
            eprintln!("skipped the other spelling: the volume tells case apart");
        }
        store.trust(&projects.join("alias")).unwrap();
        assert_eq!(store.list().len(), 1);
    }

    #[test]
    fn a_remote_workspaces_folder_and_those_above_it_are_never_trusted() {
        let (store, _projects, base) = setup("trust-remote");
        let remote = base.join("data/remote/0123456789abcdef/project");
        std::fs::create_dir_all(&remote).unwrap();
        assert!(store.refuses(&remote));
        assert!(store.trust(&remote).is_err());
        assert!(
            store.trust(&base.join("data")).is_err(),
            "a folder above would trust it too"
        );
        assert!(!store.is_trusted(&remote.join("src")));
        assert!(store.list().is_empty());
    }

    #[test]
    fn revoking_a_folder_ends_its_trust_but_not_that_of_a_folder_above() {
        let (store, projects, _base) = setup("trust-revoke");
        store.trust(&projects).unwrap();
        store.trust(&projects.join("app")).unwrap();
        assert!(store.revoke(&projects.join("app")).unwrap());
        assert!(!store.revoke(&projects.join("app")).unwrap());
        assert!(store.is_trusted(&projects.join("app")));
        assert!(store.revoke(&projects).unwrap());
        assert!(!store.is_trusted(&projects.join("app")));
        assert!(store.list().is_empty());
    }

    #[test]
    fn folders_that_hold_far_more_than_a_project_are_too_broad() {
        let home = Path::new("/Users/someone");
        for path in [
            "/",
            "/Users",
            "/Users/someone",
            "/Volumes",
            "/Volumes/Backup",
            "/System/Volumes/Data",
            "/Users/someone/Downloads",
            "/Users/someone/Desktop",
            "/Users/someone/Documents",
            "/Users/someone/Library",
            "/Users/someone/downloads",
        ] {
            assert!(too_broad(Path::new(path), home), "{path}");
        }
        for path in [
            "/Users/someone/Repos",
            "/Users/someone/Repos/app",
            "/Users/someone/Documents/app",
            "/Users/someone/Library/Mobile Documents/app",
            "/Volumes/Backup/app",
            "/Users/other/Downloads",
            "/opt/work",
        ] {
            assert!(!too_broad(Path::new(path), home), "{path}");
        }
    }

    #[test]
    fn a_too_broad_folder_is_refused_and_a_stored_one_trusts_nothing() {
        let (store, projects, base) = setup("trust-broad");
        let home = base.join("home");
        std::fs::create_dir_all(home.join("Downloads/repo")).unwrap();
        assert!(store.refuses(&home));
        assert!(store.refuses(&home.join("Downloads")));
        assert!(!store.refuses(&home.join("Downloads/repo")));
        assert!(store.trust(&home).is_err());
        assert!(store.trust(&home.join("Downloads")).is_err());
        assert!(store.list().is_empty());
        std::fs::create_dir_all(store.file.parent().unwrap()).unwrap();
        let roots = [base.to_path_buf(), home.join("Downloads"), projects.join("app")];
        let stored = serde_json::json!({"version": 1, "roots": roots});
        std::fs::write(&store.file, stored.to_string()).unwrap();
        assert!(!store.is_trusted(&home.join("Downloads/repo")));
        assert!(!store.is_trusted(&projects.join("other")));
        assert!(store.is_trusted(&projects.join("app/src")));
    }

    #[test]
    fn a_damaged_file_trusts_nothing_and_is_set_aside_on_the_next_change() {
        let (store, projects, _base) = setup("trust-damaged");
        std::fs::create_dir_all(store.file.parent().unwrap()).unwrap();
        std::fs::write(&store.file, "{ not json").unwrap();
        assert!(!store.is_trusted(&projects));
        store.trust(&projects.join("app")).unwrap();
        assert!(store.is_trusted(&projects.join("app")));
        let aside = store.file.with_file_name(DAMAGED);
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{ not json");
    }

    #[test]
    fn a_file_from_a_newer_version_is_read_but_never_overwritten() {
        let (store, projects, _base) = setup("trust-newer");
        std::fs::create_dir_all(store.file.parent().unwrap()).unwrap();
        let original = format!(
            r#"{{"version": 9, "roots": [{:?}], "future": true}}"#,
            projects.join("app")
        );
        std::fs::write(&store.file, &original).unwrap();
        assert!(store.is_trusted(&projects.join("app/src")));
        assert!(store.trust(&projects.join("other")).is_err());
        assert_eq!(std::fs::read_to_string(&store.file).unwrap(), original);
    }

    #[test]
    fn a_link_whose_target_changed_is_judged_anew_while_the_file_stays_the_same() {
        let (store, projects, _base) = setup("trust-relinked");
        store.trust(&projects.join("app")).unwrap();
        let before = std::fs::read(&store.file).unwrap();
        let link = projects.join("link");
        symlink(projects.join("app"), &link).unwrap();
        assert!(store.is_trusted(&link.join("src")));
        std::fs::remove_file(&link).unwrap();
        symlink(projects.join("other"), &link).unwrap();
        assert!(!store.is_trusted(&link.join("src")));
        assert!(!store.is_trusted(&link));
        assert_eq!(std::fs::read(&store.file).unwrap(), before);
    }

    #[test]
    fn a_trusted_link_counts_for_the_folder_it_leads_to_now() {
        let (store, projects, _base) = setup("trust-root-relinked");
        let link = projects.join("root-link");
        symlink(projects.join("app"), &link).unwrap();
        let stored = serde_json::json!({"version": 1, "roots": [link]});
        std::fs::create_dir_all(store.file.parent().unwrap()).unwrap();
        std::fs::write(&store.file, stored.to_string()).unwrap();
        assert!(store.is_trusted(&projects.join("app/src")));
        std::fs::remove_file(&link).unwrap();
        symlink(projects.join("other"), &link).unwrap();
        assert!(!store.is_trusted(&projects.join("app/src")));
        assert!(store.is_trusted(&projects.join("other")));
    }

    #[test]
    fn an_edited_file_is_read_again() {
        let (store, projects, _base) = setup("trust-edited");
        store.trust(&projects.join("app")).unwrap();
        assert!(store.is_trusted(&projects.join("app")));
        let stored = serde_json::json!({"version": 1, "roots": [canonical(&projects.join("other"))]});
        std::fs::write(&store.file, stored.to_string()).unwrap();
        assert!(!store.is_trusted(&projects.join("app")));
        assert!(store.is_trusted(&projects.join("other")));
    }

    #[test]
    fn a_path_that_leads_nowhere_clear_is_never_trusted() {
        let (store, projects, base) = setup("trust-unclear");
        store.trust(&projects).unwrap();
        let outside = base.join("outside");
        symlink(&outside, projects.join("dangling")).unwrap();
        assert!(!store.is_trusted(&projects.join("dangling")));
        assert!(!store.is_trusted(&projects.join("dangling/src")));
        assert!(store.trust(&projects.join("dangling")).is_err());
        assert!(!store.is_trusted(&projects.join("app/missing/../../../outside")));
        assert!(store.is_trusted(&projects.join("app/../other")));
    }

    #[test]
    fn a_link_into_a_remote_workspaces_copy_is_never_trusted() {
        let (store, projects, base) = setup("trust-remote-link");
        let copy = base.join("data/remote/0123456789abcdef/project");
        std::fs::create_dir_all(&copy).unwrap();
        store.trust(&projects.join("app")).unwrap();
        symlink(&copy, projects.join("app/copy")).unwrap();
        assert!(!store.is_trusted(&projects.join("app/copy")));
        assert!(store.is_trusted(&projects.join("app/src")));
    }

    #[test]
    fn an_unreadable_file_trusts_nothing_and_is_never_overwritten() {
        use std::os::unix::fs::PermissionsExt;
        let (store, projects, _base) = setup("trust-unreadable");
        store.trust(&projects.join("app")).unwrap();
        let before = std::fs::read(&store.file).unwrap();
        let mode = |mode| std::fs::set_permissions(&store.file, std::fs::Permissions::from_mode(mode)).unwrap();
        mode(0o000);
        assert!(!store.is_trusted(&projects.join("app")));
        let error = store.trust(&projects.join("other")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(store.revoke(&projects.join("app")).is_err());
        assert!(!store.file.with_file_name(DAMAGED).exists());
        mode(0o644);
        assert_eq!(std::fs::read(&store.file).unwrap(), before);
        assert!(store.is_trusted(&projects.join("app")));
        assert!(!store.is_trusted(&projects.join("other")));
    }
}
