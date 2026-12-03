//! The folder a file list shows: the tree, read one folder at a time on the disk lane, and the watcher that keeps it
//! current as long as the folder exists.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_core::main_thread::main_soon;
use ide_project::{Entry, Tree, TreeOptions, WatchEvent, Watcher};

/// A folder of the tree with its entries as last read, `None` once the tree no longer follows it.
pub type Listing = (PathBuf, Option<Arc<[Entry]>>);

/// What shows the folders that were read below a root, on the main thread.
type Show = Arc<dyn Fn(&Path, &[Listing]) + Send + Sync>;

/// A folder as its file list reads it.
pub struct Folder {
    root: PathBuf,
    /// Locked only off the main thread, by the watcher and the disk lane, which read the disk while they hold it.
    tree: Arc<Mutex<Tree>>,
    show: Show,
    watcher: Option<Watcher>,
}

impl Folder {
    /// Starts reading the top of `root`; what is read reaches `show` on the main thread with the root, its links
    /// resolved. `watch` starts the watcher of
    /// that root, which keeps the tree current through the [`Follower`]; without one the list
    /// follows only what the user opens.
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
        let folder = Folder {
            root,
            tree,
            show,
            watcher,
        };
        folder.expand(&folder.root);
        Ok(folder)
    }

    /// Whether the watcher runs, which an app's watcher may refuse for `/` and the home folder.
    pub fn is_watching(&self) -> bool {
        self.watcher.is_some()
    }

    /// The folder with its links resolved.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reads the folder `dir` unless the tree holds it, and shows its entries.
    pub fn expand(&self, dir: &Path) {
        let dir = dir.to_path_buf();
        self.on_disk(move |tree| {
            // A folder that cannot be read lists as none.
            let _ = tree.expand(&dir);
            vec![dir]
        });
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

    /// Runs `work` with the tree on the disk lane and shows the folders it names, as they are then.
    fn on_disk(&self, work: impl FnOnce(&mut Tree) -> Vec<PathBuf> + Send + 'static) {
        let (tree, show, root) = (self.tree.clone(), self.show.clone(), self.root.clone());
        let queued = ide_core::lane::DISK.try_run(move || {
            let mut tree = tree.lock_ignoring_poison();
            let dirs = work(&mut tree);
            if !dirs.is_empty() {
                let listings = listings(&tree, dirs);
                main_soon(move || show(&root, &listings));
            }
        });
        if queued.is_err() {
            ide_core::diag::report("reading a folder", "the disk lane is full");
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

fn listings(tree: &Tree, dirs: Vec<PathBuf>) -> Vec<Listing> {
    dirs.into_iter()
        .map(|dir| {
            let entries = tree.listed(&dir);
            (dir, entries)
        })
        .collect()
}
