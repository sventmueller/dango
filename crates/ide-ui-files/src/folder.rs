//! The folder a file list shows: the tree, read one folder at a time on a lane of its own, and the watcher that keeps
//! it current as long as the folder exists.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_core::lane::Lane;
use ide_core::main_thread::main_soon;
use ide_project::{Entry, RescanReason, Tree, TreeOptions, WatchEvent, Watcher};

/// Reading the folders the user opens, one at a time, as closing a folder counts only after its opening. A folder on a
/// volume that hangs, or one whose watcher holds the tree, so holds up no save on `DISK`.
static FOLDERS: Lane = Lane::with_start("ide-tree-folders", 1, 256, ide_core::priority::user_initiated);

/// A folder of the tree with its entries as last read, `None` once the tree no longer follows it.
pub type Listing = (PathBuf, Option<Arc<[Entry]>>);

/// What shows the folders that were read below a root, on the main thread.
type Show = Arc<dyn Fn(&Path, &[Listing]) + Send + Sync>;

/// A folder as its file list reads it.
pub struct Folder {
    root: PathBuf,
    /// Locked only off the main thread, by the watcher and the folders' lane, which read the disk while they hold it.
    tree: Arc<Mutex<Tree>>,
    show: Show,
    watcher: Option<Watcher>,
    /// Why the folders that were opened last could not be read, until someone asks.
    refused: Arc<Mutex<HashMap<PathBuf, io::ErrorKind>>>,
}

impl Folder {
    /// Opens `root`, asking the disk, so on a worker where the folder may lie on a volume that hangs. Nothing is read
    /// yet: the list that shows the folder has it [`expand`](Folder::expand) its root once it is in place, and what is
    /// read reaches `show` on the main thread with the root, its links resolved. `watch` starts the watcher of that
    /// root, which keeps the tree current through the [`Follower`]; without one the list follows only what the user
    /// opens.
    pub fn open(
        root: &Path,
        options: TreeOptions,
        show: impl Fn(&Path, &[Listing]) + Send + Sync + 'static,
        watch: impl FnOnce(&Path, Follower) -> std::io::Result<Watcher>,
    ) -> std::io::Result<Folder> {
        let tree = Tree::new(root, options)?;
        let root = tree.root().to_path_buf();
        let tree = Arc::new(Mutex::new(tree));
        let show: Show = Arc::new(show);
        let follower = Follower { tree: tree.clone() };
        let watcher = watch(&root, follower)
            .inspect_err(|error| ide_core::diag::report("file watcher", error))
            .ok();
        Ok(Folder {
            root,
            tree,
            show,
            watcher,
            refused: Arc::default(),
        })
    }

    /// Whether the watcher runs, which an app's watcher may refuse for `/` and the home folder.
    pub fn is_watching(&self) -> bool {
        self.watcher.is_some()
    }

    /// The folder with its links resolved.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reads the folder `dir` unless the tree holds it, and shows its entries; one that cannot be read lists as none,
    /// and [`Folder::take_refusal`] says why.
    pub fn expand(&self, dir: &Path) {
        let dir = dir.to_path_buf();
        let refused = self.refused.clone();
        self.on_disk(move |tree| {
            let failed = tree.expand(&dir).err().map(|error| error.kind());
            let mut refused = refused.lock_ignoring_poison();
            match failed {
                Some(kind) => refused.insert(dir.clone(), kind),
                None => refused.remove(&dir),
            };
            vec![dir]
        });
    }

    /// Why the folder `dir` could not be read when it was last opened, once.
    pub fn take_refusal(&self, dir: &Path) -> Option<io::ErrorKind> {
        self.refused.lock_ignoring_poison().remove(dir)
    }

    /// Forgets `dir` and every folder below it, after what was asked before.
    pub fn collapse(&self, dir: &Path) {
        let dir = dir.to_path_buf();
        self.on_disk(move |tree| {
            tree.collapse(&dir);
            Vec::new()
        });
    }

    /// Lists with `options` from now on, and shows the folders that changed.
    pub fn set_options(&self, options: TreeOptions) {
        self.on_disk(move |tree| tree.set_options(options));
    }

    /// Reads every open folder again once the root, which was gone, is back, as its watcher does not report that; else
    /// shows the root as still gone.
    pub fn recheck_root(&self) {
        let root = self.root.clone();
        self.on_disk(move |tree| recheck(tree, root));
    }

    /// Runs `work` with the tree on the folders' lane and shows the folders it names, as they are then.
    fn on_disk(&self, work: impl FnOnce(&mut Tree) -> Vec<PathBuf> + Send + 'static) {
        let (tree, show, root) = (self.tree.clone(), self.show.clone(), self.root.clone());
        let queued = FOLDERS.try_run(move || {
            let mut tree = tree.lock_ignoring_poison();
            let dirs = work(&mut tree);
            if !dirs.is_empty() {
                let listings = listings(&tree, dirs);
                main_soon(move || show(&root, &listings));
            }
        });
        if queued.is_err() {
            ide_core::diag::report("reading a folder", "the folders' lane is full");
        }
    }
}

/// The tree as its watcher keeps it current, off the main thread.
pub struct Follower {
    tree: Arc<Mutex<Tree>>,
}

impl Follower {
    /// Has the tree follow `event`; the folders that changed reach `show` on the main thread.
    pub fn apply(&self, event: &WatchEvent, show: impl FnOnce(&[Listing]) + Send + 'static) {
        let mut tree = self.tree.lock_ignoring_poison();
        let dirs = tree.apply(event);
        if !dirs.is_empty() {
            let listings = listings(&tree, dirs);
            // Queued while the lock is held, so the main thread gets the readings in the order they were made.
            main_soon(move || show(&listings));
        }
    }

    /// Whether `event` is about more than files git ignores.
    pub fn concerns_git(&self, event: &WatchEvent) -> bool {
        self.tree.lock_ignoring_poison().concerns_git(event)
    }
}

/// The folders to show once more after a look whether `root`, which was gone, is back.
fn recheck(tree: &mut Tree, root: PathBuf) -> Vec<PathBuf> {
    ide_core::main_guard::blocking("looking for a list's folder");
    if !root.is_dir() {
        return vec![root];
    }
    // The tree dropped the root when it could not read it; the folders that were open may still hold entries.
    let _ = tree.expand(&root);
    let mut dirs = tree.apply(&WatchEvent::Rescan(RescanReason::Dropped));
    if !dirs.contains(&root) {
        dirs.push(root);
    }
    dirs
}

fn listings(tree: &Tree, dirs: Vec<PathBuf>) -> Vec<Listing> {
    ide_core::main_guard::blocking("listing a folder");
    dirs.into_iter()
        .map(|dir| {
            // The root that went away reads as empty once its entries left with it; it lists as none, as it is gone.
            let gone = dir == tree.root() && !dir.is_dir();
            let entries = tree.listed(&dir).filter(|_| !gone);
            (dir, entries)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    use ide_core::testing::{Scratch, eventually};

    use super::*;

    #[test]
    fn a_root_that_went_away_lists_as_none_until_it_is_back() {
        let scratch = Scratch::new("files-root-gone");
        std::fs::create_dir(scratch.path().join("project")).unwrap();
        std::fs::write(scratch.path().join("project/a.txt"), "").unwrap();
        let mut tree = Tree::new(&scratch.path().join("project"), TreeOptions { show_ignored: false }).unwrap();
        let root = tree.root().to_path_buf();
        tree.expand(&root).unwrap();
        let moved = root.with_file_name("moved");
        std::fs::rename(&root, &moved).unwrap();
        let dirs = tree.apply(&WatchEvent::Rescan(RescanReason::Dropped));
        assert_eq!(listings(&tree, dirs), [(root.clone(), None)]);
        let dirs = recheck(&mut tree, root.clone());
        assert_eq!(listings(&tree, dirs), [(root.clone(), None)]);
        std::fs::rename(&moved, &root).unwrap();
        let dirs = recheck(&mut tree, root.clone());
        let listed = listings(&tree, dirs);
        let names: Vec<_> = listed
            .iter()
            .flat_map(|(_, entries)| entries.iter().flat_map(|e| e.iter()))
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, ["a.txt"]);
    }

    #[test]
    fn a_root_that_never_left_is_shown_once_more_with_its_entries() {
        let scratch = Scratch::new("files-root-stays");
        std::fs::write(scratch.path().join("a.txt"), "").unwrap();
        let mut tree = Tree::new(scratch.path(), TreeOptions { show_ignored: false }).unwrap();
        let root = tree.root().to_path_buf();
        tree.expand(&root).unwrap();
        let dirs = recheck(&mut tree, root.clone());
        assert_eq!(dirs.iter().filter(|dir| **dir == root).count(), 1);
        let listed = listings(&tree, vec![root.clone()]);
        let names: Vec<_> = listed[0]
            .1
            .iter()
            .flat_map(|e| e.iter())
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, ["a.txt"]);
    }

    #[test]
    fn a_folder_the_tree_does_not_hold_lists_as_none_and_an_empty_one_as_empty() {
        let scratch = Scratch::new("files-unread");
        std::fs::create_dir(scratch.path().join("closed")).unwrap();
        std::fs::create_dir(scratch.path().join("empty")).unwrap();
        let mut tree = Tree::new(scratch.path(), TreeOptions { show_ignored: false }).unwrap();
        let root = tree.root().to_path_buf();
        tree.expand(&root).unwrap();
        tree.expand(&root.join("empty")).unwrap();
        let listed = listings(&tree, vec![root.join("closed"), root.join("empty")]);
        assert_eq!(listed[0], (root.join("closed"), None));
        assert_eq!(listed[1].1.as_deref().map(<[Entry]>::len), Some(0));
        tree.collapse(&root);
        assert_eq!(listings(&tree, vec![root.join("empty")]), [(root.join("empty"), None)]);
    }

    #[test]
    fn a_folder_that_waits_for_its_tree_holds_up_no_save() {
        let scratch = Scratch::new("files-lane");
        let options = TreeOptions { show_ignored: false };
        let unwatched = |_: &Path, _| Err(io::Error::other("not watched"));
        let folder = Folder::open(scratch.path(), options, |_, _| (), unwatched).unwrap();
        let held = folder.tree.lock_ignoring_poison();
        folder.expand(folder.root());
        let (saved, heard) = std::sync::mpsc::channel();
        ide_core::lane::DISK.try_run(move || saved.send(()).unwrap()).unwrap();
        heard.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(held);
    }

    #[test]
    fn a_folder_that_cannot_be_read_says_why_once() {
        let scratch = Scratch::new("files-refused");
        std::fs::create_dir(scratch.path().join("locked")).unwrap();
        let options = TreeOptions { show_ignored: false };
        let unwatched = |_: &Path, _| Err(io::Error::other("not watched"));
        let folder = Folder::open(scratch.path(), options, |_, _| (), unwatched).unwrap();
        let locked = folder.root().join("locked");
        std::fs::set_permissions(&locked, Permissions::from_mode(0o000)).unwrap();
        folder.expand(&locked);
        let mut refusal = None;
        eventually(Duration::from_secs(5), "the folder is read", || {
            refusal = folder.take_refusal(&locked);
            refusal.is_some()
        });
        std::fs::set_permissions(&locked, Permissions::from_mode(0o755)).unwrap();
        assert_eq!(refusal, Some(io::ErrorKind::PermissionDenied));
        assert_eq!(folder.take_refusal(&locked), None);
        folder.expand(&locked);
        eventually(Duration::from_secs(5), "the folder is read again", || {
            folder.tree.lock_ignoring_poison().listed(&locked).is_some()
        });
        assert_eq!(folder.take_refusal(&locked), None);
    }
}
