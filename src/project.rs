//! A window's folder: its tree, kept current by the file system watcher, quick open and whether the user trusts it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
#[cfg(not(feature = "selftest"))]
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_core::lane::{Answer, Lane, Refused};
use ide_core::settings::Settings;
use ide_project::{QuickOpen, RescanReason, TreeOptions, TrustStore, WatchEvent, Watcher};
use ide_ui_agent::PastSession;
use ide_ui_files::{Folder, Follower, Listing};
use ide_ui_settings::keys;

use crate::agent_tab::KeptAgent;

pub(crate) struct Project {
    /// The tree with its watcher, which the window's file list shows.
    folder: Rc<Folder>,
    quick_open: Option<Arc<QuickOpen>>,
    /// What hears the watcher's reports, which a rescan asked for by the app reaches too.
    heard: Option<Heard>,
    /// The project's settings and layout trust the watcher while it runs.
    _watched: Option<ide_core::settings::Watched>,
    sessions: Sessions,
}

/// A folder opened off the main thread, which a window takes up with [`Project::of`].
pub(crate) struct Opened {
    folder: Folder,
    quick_open: Option<Arc<QuickOpen>>,
    heard: Option<Heard>,
    watched: Option<ide_core::settings::Watched>,
    options: TreeOptions,
    /// Whether the user trusted the folder as it was opened.
    trusted: bool,
    sessions: Sessions,
}

/// The sessions of the agent tabs a folder's layout keeps, as far as they were found when the folder was opened.
type Sessions = HashMap<String, PastSession>;

/// Reads the layout kept for `root`, which leaves it in memory for the window, and looks up the sessions of its agent
/// tabs.
fn kept_sessions(root: &Path) -> Sessions {
    let Some(layout) = ide_layout::load(root) else {
        return Sessions::new();
    };
    (layout.tabs.iter())
        .flat_map(ide_layout::WindowTab::documents)
        .filter_map(ide_layout::Tab::read)
        .filter_map(|KeptAgent(kept)| {
            let found = ide_ui_agent::past_session(root, &kept.session)?;
            Some((kept.session, found))
        })
        .collect()
}

impl Opened {
    pub(crate) fn is_trusted(&self) -> bool {
        self.trusted
    }
}

/// The threads that open the folders of windows, apart from those that read files: a folder on a network volume that
/// hangs holds its thread for good.
static FOLDERS: Lane = Lane::with_start("ide-folders", 8, 64, ide_core::priority::user_initiated);

/// How long a window waits for its folder before it shows without it.
#[cfg(not(feature = "selftest"))]
fn patience(_folder: &Path) -> Duration {
    Duration::from_millis(4)
}
#[cfg(feature = "selftest")]
use selftest_probe::patience;

/// What follows the folders of the windows, told by their watchers.
pub(crate) trait FollowsFolder: Send + Sync {
    /// The folders of `listings` below `root` were read; on the main thread.
    fn listed(&self, root: &Path, listings: &[Listing]);

    /// Something below `root` changed; `only_ignored` when git ignores all of it. On the watcher's thread.
    fn changed(&self, root: &Path, event: &WatchEvent, only_ignored: bool);
}

/// Opens `root` as [`Project::open`] does, off the main thread.
pub(crate) fn open_soon(
    root: PathBuf,
    copy: Option<CopyHook>,
    follows: Arc<dyn FollowsFolder>,
) -> Result<Answer<std::io::Result<Opened>>, Refused> {
    FOLDERS.ask_within(patience(&root), move || Project::open(&root, copy, follows))
}

type Heard = Arc<Mutex<dyn FnMut(WatchEvent) + Send>>;

/// What hears of paths someone else changed in a remote workspace's copy.
pub(crate) type CopyHook = ide_ui_remote::WatcherHook;

impl Project {
    /// Opens `root` and starts watching it, asking the disk; `follows` hears of the folders read and of what changes. In
    /// a remote workspace `copy` hears of changed files, so that what someone else changed in the copy is set right.
    pub(crate) fn open(
        root: &Path,
        copy: Option<CopyHook>,
        follows: Arc<dyn FollowsFolder>,
    ) -> std::io::Result<Opened> {
        ide_core::main_guard::blocking("opening a folder");
        let options = TreeOptions {
            show_ignored: Settings::load_user().get(&keys::SHOW_IGNORED_FILES),
        };
        let lists = Arc::clone(&follows);
        let mut quick_open = None;
        let mut heard = None;
        let folder = Folder::open(
            root,
            options,
            move |root, listings| lists.listed(root, listings),
            |root, follower| {
                quick_open = QuickOpen::start(root, |_| ())
                    .inspect_err(|error| crate::diag::report("quick open index", error))
                    .ok()
                    .map(Arc::new);
                let handler: Heard = Arc::new(Mutex::new(hearing(root, follower, quick_open.clone(), copy, follows)));
                heard = Some(handler.clone());
                Watcher::start(root, move |event| (handler.lock_ignoring_poison())(event))
            },
        )?;
        let watched = folder
            .is_watching()
            .then(|| ide_core::settings::Watched::new(folder.root()));
        Ok(Opened {
            trusted: TrustStore::open().is_trusted(folder.root()),
            sessions: kept_sessions(folder.root()),
            folder,
            quick_open,
            heard,
            watched,
            options,
        })
    }

    /// Takes up `opened` on the main thread, with the setting of the ignored files as it is now.
    pub(crate) fn of(opened: Opened) -> Project {
        let show_ignored = Settings::load_user().get(&keys::SHOW_IGNORED_FILES);
        if opened.options.show_ignored != show_ignored {
            opened.folder.set_options(TreeOptions { show_ignored });
        }
        Project {
            folder: Rc::new(opened.folder),
            quick_open: opened.quick_open,
            heard: opened.heard,
            _watched: opened.watched,
            sessions: opened.sessions,
        }
    }

    /// Reads the whole folder again, as after missed changes, such as when a remote workspace's copy changed more at
    /// once than a watcher reports one by one.
    pub(crate) fn rescan(&self) {
        let Some(heard) = self.heard.clone() else { return };
        let started = ide_core::thread::detach("rescanning a folder", move || {
            (heard.lock_ignoring_poison())(WatchEvent::Rescan(RescanReason::Overflow));
        });
        if let Err(unstarted) = started {
            crate::diag::report("rescanning a folder", unstarted.error);
        }
    }

    /// The session `session` as it was found when the folder was opened.
    pub(crate) fn past_session(&self, session: &str) -> Option<PastSession> {
        self.sessions.get(session).cloned()
    }

    pub(crate) fn root(&self) -> &Path {
        self.folder.root()
    }

    /// The folder as the file list reads it.
    pub(crate) fn folder(&self) -> &Rc<Folder> {
        &self.folder
    }

    pub(crate) fn quick_open(&self) -> Option<&QuickOpen> {
        self.quick_open.as_deref()
    }

    /// Lists with `options` from now on, and hands the folders that changed to what follows the folder.
    pub(crate) fn set_options(&self, options: TreeOptions) {
        self.folder.set_options(options);
    }
}

/// What hears the reports of the watcher of `root`, whose tree follows through `follower`, and tells `follows` what
/// changed.
fn hearing(
    root: &Path,
    follower: Follower,
    quick_open: Option<Arc<QuickOpen>>,
    copy: Option<CopyHook>,
    follows: Arc<dyn FollowsFolder>,
) -> impl FnMut(WatchEvent) + Send + 'static {
    let root = root.to_path_buf();
    move |event| {
        changed_outside(&root, &event);
        if let Some(quick_open) = &quick_open {
            quick_open.changed(&event);
        }
        if let (Some(copy), WatchEvent::Changed(changes)) = (&copy, &event) {
            copy(&changes.files.keys().cloned().collect::<Vec<_>>());
        }
        let (listed, lists) = (root.clone(), Arc::clone(&follows));
        follower.apply(&event, move |listings| lists.listed(&listed, listings));
        follows.changed(&root, &event, !follower.concerns_git(&event));
    }
}

/// Hands what a watcher of `root` reports to the stores of the settings and the state, on the watcher's thread.
pub(crate) fn changed_outside(root: &Path, event: &WatchEvent) {
    match event {
        WatchEvent::Changed(changes) => {
            let paths: Vec<&Path> = changes
                .files
                .keys()
                .chain(&changes.dirs)
                .chain(&changes.subtrees)
                .map(PathBuf::as_path)
                .collect();
            if !paths.is_empty() {
                ide_core::settings::changed_outside(&paths);
            }
        }
        WatchEvent::Rescan(_) => ide_core::settings::changed_outside(&[root]),
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
