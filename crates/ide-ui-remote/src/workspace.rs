//! One remote workspace: its machine, its connection and its folders on this Mac, and what it says of them.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_mirror::Mirror;
use ide_remote::{Connection, State, Target};

use crate::store::{CurrentGit, Writes};

/// What the sheets and questions of the app's remote workspaces share.
#[derive(Default)]
pub(crate) struct Shared {
    /// The accounts whose kept password the keychain refused, which it is not asked for again this session.
    pub(crate) refused: RefCell<HashSet<String>>,
    /// The sheet that asks ssh's question now and the one that asks for a machine.
    #[cfg(feature = "selftest")]
    pub(crate) asking: RefCell<Option<crate::ask::Asking>>,
    #[cfg(feature = "selftest")]
    pub(crate) sheet: RefCell<Option<crate::sheet::Asking>>,
}

/// A remote workspace's machine, its connection and its folders on this Mac.
pub struct Remote {
    pub(crate) target: RefCell<Target>,
    pub(crate) connection: RefCell<Arc<Connection>>,
    pub(crate) token: String,
    /// The folder the workspace's tabs and agents start in on this Mac.
    pub base: PathBuf,
    /// `base` with its links resolved, once it is there.
    pub(crate) real_base: ide_ui_common::disk::RealPaths,
    /// The stand-ins of the agent programs installed there.
    pub(crate) bin: PathBuf,
    pub(crate) state: RefCell<State>,
    /// The home folder there, once a look at the machine found it.
    pub(crate) home: RefCell<Option<String>>,
    /// Whether the password from the keychain went to ssh in this opening already, so a wrong one is asked for.
    pub(crate) tried_password: Cell<bool>,
    pub(crate) shared: Rc<Shared>,
    /// The read-only copy of the files there, which `base` holds (E207).
    pub(crate) mirror: Arc<Mutex<Mirror>>,
    /// What writes the copy's files on the server, with the workspace's own queue (E211).
    pub(crate) store: Arc<Writes>,
    /// What opens a file of the copy once it came from the server, by the number its fetch answers with.
    pub(crate) waiting: RefCell<Vec<(u64, Opening)>>,
    pub(crate) next_wait: Cell<u64>,
    /// The ports there forwarded to this Mac on the open connection, each with its port here (E216).
    pub(crate) forwards: RefCell<Vec<(u16, u16)>>,
    /// The host's processor and Dango server, as the last look at it found them.
    pub(crate) server: RefCell<ide_remote::server::Found>,
    /// The id the server there shows this workspace to the iPhone by, once it kept the workspace.
    pub(crate) served: RefCell<Option<String>>,
    /// The restart of the outdated server there once nothing runs in it, where the user chose it.
    pub(crate) restart: RefCell<ide_remote::restart::Restart>,
}

pub(crate) type Opening = Box<dyn FnOnce(PathBuf)>;

/// What hears, on any thread, of paths someone else changed in a remote workspace's copy.
pub type WatcherHook = Arc<dyn Fn(&[PathBuf]) + Send + Sync>;

impl Remote {
    /// Whether `folder` is the workspace's folder on this Mac, also with its links resolved.
    pub fn is_base(&self, folder: &Path) -> bool {
        folder == self.base || folder == self.real_base.resolve(&self.base)
    }

    /// The home folder there, once the connection looked at the machine.
    pub fn home_there(&self) -> Option<String> {
        self.home.borrow().clone()
    }

    /// The machine and folder.
    pub fn target(&self) -> Target {
        self.target.borrow().clone()
    }

    pub fn mirror(&self) -> Mirror {
        self.mirror.lock_ignoring_poison().clone()
    }

    /// Where git runs for the copy: on the server once the user let the workspace run programs there, nowhere before
    /// (E209, E212).
    pub fn git_place(&self) -> ide_git::Where {
        let mirror = self.mirror();
        match mirror.runs_there() {
            Some(true) => ide_git::Where::There(mirror.git_server()),
            _ => ide_git::Where::Waits,
        }
    }

    /// Git on the server of the copy the workspace has whenever it runs, refusing until the user let the workspace run
    /// programs there (E209), for what outlives a moment such as an agent session's checkpoints (phase 16 stage 7a).
    pub fn current_git_server(&self) -> Arc<dyn ide_git::Server> {
        Arc::new(CurrentGit(self.mirror.clone()))
    }

    /// What writes the files of the copy on the server, as saving, the file list and replacing do (E211).
    pub fn store(&self) -> Arc<dyn ide_document::Store> {
        self.store.clone()
    }

    /// What tells the copy, from any thread, that someone else changed paths in it, as the app's watcher sees them;
    /// it reaches the copy the workspace has then, also after `retarget`.
    pub fn watcher_hook(&self) -> WatcherHook {
        let mirror = self.mirror.clone();
        Arc::new(move |paths| mirror.lock_ignoring_poison().changed_here(paths))
    }

    /// `path` as the copy names it, for a path an agent, a diff, a link or a shell (OSC 7) gave from there (E214): one
    /// of the copy as it is, a relative one in the workspace's folder; `None` for a path outside the folder there,
    /// which no file of this Mac stands for (E209).
    pub fn here(&self, path: &Path) -> Option<PathBuf> {
        if path.starts_with(&self.base) {
            return Some(path.to_path_buf());
        }
        if path.is_relative() {
            return ide_remote::path_map::PathMap::new(&self.base, "/").to_here(&Path::new("/").join(path));
        }
        ide_remote::registry::path_map(&self.base)?.to_here(path)
    }

    /// The folder or file there that `path` in the copy stands for.
    pub fn there(&self, path: &Path) -> Option<PathBuf> {
        ide_remote::registry::path_map(&self.base)?.to_there(path)
    }

    /// Where its connection is.
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }

    /// Where a shell of the workspace is, as titles show it: `account:folder` with the folder its shell reported
    /// last, else the workspace's own, `~` standing for the home folder there.
    pub fn place(&self, reported: Option<&Path>) -> String {
        let target = self.target.borrow();
        let folder = match reported {
            Some(folder) => from_home(&folder.to_string_lossy(), self.home.borrow().as_deref()),
            None if target.folder.is_empty() => "~".to_string(),
            None => target.folder.clone(),
        };
        format!("{}:{folder}", target.account())
    }

    /// The connection the workspace has now, for a program the app runs there over its master, such as a debug adapter
    /// (E216).
    pub fn connection(&self) -> Arc<Connection> {
        self.connection.borrow().clone()
    }
}

/// `folder` there with `~` for the `home` folder there.
pub(crate) fn from_home(folder: &str, home: Option<&str>) -> String {
    let Some(home) = home
        .map(|home| home.trim_end_matches('/'))
        .filter(|home| !home.is_empty())
    else {
        return folder.to_string();
    };
    match folder.strip_prefix(home) {
        Some("" | "/") => "~".to_string(),
        Some(rest) if rest.starts_with('/') => format!("~{rest}"),
        _ => folder.to_string(),
    }
}
