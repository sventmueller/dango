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
use ide_ui_files::{Folder, Follower};
use ide_ui_settings::keys;

use crate::agent_tab::KeptAgent;
use crate::util::main_soon;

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

/// Opens `root` as [`Project::open`] does, off the main thread.
pub(crate) fn open_soon(root: PathBuf, copy: Option<CopyHook>) -> Result<Answer<std::io::Result<Opened>>, Refused> {
    FOLDERS.ask_within(patience(&root), move || Project::open(&root, copy))
}

type Heard = Arc<Mutex<dyn FnMut(WatchEvent) + Send>>;

/// What hears of paths someone else changed in a remote workspace's copy (E210).
pub(crate) type CopyHook = ide_ui_remote::WatcherHook;

impl Project {
    /// Opens `root` and starts watching it, asking the disk; folders read reach `crate::window::tree_listed`, changed
    /// folders the tree, the open editors and the project search, changed files `ide_ui_lsp::files_changed`, every
    /// change outside what git ignores `ide_ui_git::changed` and `crate::ci_panel::changed`, a changed `.vscode/launch.json` the debugger's
    /// configurations, and a change in `.git` the editors' change marks,
    /// all on the main thread; a missed change reaches the language servers too. In a remote workspace `copy` hears
    /// of changed files, so that what someone else changed in the copy is set right.
    pub(crate) fn open(root: &Path, copy: Option<CopyHook>) -> std::io::Result<Opened> {
        ide_core::main_guard::blocking("opening a folder");
        let options = TreeOptions {
            show_ignored: Settings::load_user().get(&keys::SHOW_IGNORED_FILES),
        };
        let mut quick_open = None;
        let mut heard = None;
        let folder = Folder::open(root, options, crate::window::tree_listed, |root, follower| {
            quick_open = QuickOpen::start(root, |_| ())
                .inspect_err(|error| crate::diag::report("quick open index", error))
                .ok()
                .map(Arc::new);
            let handler: Heard = Arc::new(Mutex::new(hearing(root, follower, quick_open.clone(), copy)));
            heard = Some(handler.clone());
            Watcher::start(root, move |event| (handler.lock_ignoring_poison())(event))
        })?;
        let watched = folder
            .is_watching()
            .then(|| ide_core::settings::Watched::new(folder.root()));
        Ok(Opened {
            trusted: is_trusted(folder.root()),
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
    /// once than a watcher reports one by one (E210).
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

    /// Lists with `options` from now on, and hands the folders that changed to `crate::window::tree_listed`.
    pub(crate) fn set_options(&self, options: TreeOptions) {
        self.folder.set_options(options);
    }
}

/// What hears the reports of the watcher of `root`, whose tree follows through `follower`, and tells the app what
/// changed.
fn hearing(
    root: &Path,
    follower: Follower,
    quick_open: Option<Arc<QuickOpen>>,
    copy: Option<CopyHook>,
) -> impl FnMut(WatchEvent) + Send + 'static {
    let window_root = root.to_path_buf();
    move |event| {
        crate::data_watch::changed(&window_root, &event);
        if let Some(quick_open) = &quick_open {
            quick_open.changed(&event);
        }
        if let (Some(copy), WatchEvent::Changed(changes)) = (&copy, &event) {
            copy(&changes.files.keys().cloned().collect::<Vec<_>>());
        }
        let root = window_root.clone();
        follower.apply(&event, move |listings| crate::window::tree_listed(&root, listings));
        editors_follow(&window_root, &event);
        let only_ignored = !follower.concerns_git(&event);
        if let WatchEvent::Changed(changes) = &event
            && !changes.files.is_empty()
        {
            let (root, files) = (window_root.clone(), Arc::new(changes.files.clone()));
            main_soon(move || {
                ide_ui_lsp::files_changed(&root, &files);
                if let Some(mtm) = objc2::MainThreadMarker::new() {
                    let paths: Vec<std::path::PathBuf> = files.keys().cloned().collect();
                    crate::site_preview::files_changed(mtm, &root, &paths);
                }
            });
        }
        let root = window_root.clone();
        let launch = match &event {
            WatchEvent::Changed(changes) => changes.files.contains_key(&root.join(".vscode/launch.json")),
            WatchEvent::Rescan(_) => true,
        };
        if !only_ignored || launch {
            let only_files = match &event {
                WatchEvent::Changed(changes) => changes.only_files(),
                WatchEvent::Rescan(_) => None,
            };
            main_soon(move || {
                let cx = crate::context::app();
                if !only_ignored {
                    match &only_files {
                        Some(files) => ide_ui_git::files_changed(cx.git(), &root, files),
                        None => ide_ui_git::changed(&root),
                    }
                    crate::ci_panel::changed(&cx, &root);
                }
                if launch {
                    crate::debug::launch_changed(&cx, &root);
                }
            });
        }
        let (git, files) = match &event {
            WatchEvent::Changed(changes) => (
                changes.git_changed,
                !changes.dirs.is_empty() || !changes.subtrees.is_empty(),
            ),
            WatchEvent::Rescan(_) => (true, true),
        };
        if git {
            let root = window_root.clone();
            main_soon(move || crate::editor::git_changed(&root));
        }
        if files {
            let root = window_root.clone();
            main_soon(move || crate::window::files_changed_on_disk(&root, only_ignored));
        }
        if let WatchEvent::Rescan(_) = &event {
            let root = window_root.clone();
            main_soon(move || ide_ui_lsp::rescanned(&root));
        }
    }
}

/// Has the open editors of files in the folders `event` names look at their files, whether or not the tree has read
/// those folders: an editor opened by quick open or a link sits in a folder the list never showed, and a checkout by
/// another program changes it all the same.
fn editors_follow(root: &Path, event: &WatchEvent) {
    let (dirs, below): (Vec<PathBuf>, Vec<PathBuf>) = match event {
        WatchEvent::Changed(changes) => (
            changes.dirs.iter().cloned().collect(),
            changes.subtrees.iter().cloned().collect(),
        ),
        WatchEvent::Rescan(_) => (vec![], vec![root.to_path_buf()]),
    };
    if dirs.is_empty() && below.is_empty() {
        return;
    }
    main_soon(move || {
        crate::editor::files_changed(&dirs);
        for dir in &below {
            crate::editor::check_disk_below(dir);
        }
    });
}

/// Whether the user trusts `folder` or a folder above it, asking the disk; the main thread asks `crate::trust`.
pub(crate) fn is_trusted(folder: &Path) -> bool {
    ide_core::main_guard::blocking("whether a folder is trusted");
    TrustStore::open().is_trusted(folder)
}

/// Whether `folder` holds too much to be trusted as a whole, like the home folder or Downloads (E22), asking the disk.
pub(crate) fn too_broad(folder: &Path) -> bool {
    ide_core::main_guard::blocking("whether a folder is too broad to trust");
    TrustStore::open().refuses(folder)
}

pub(crate) fn trust(folder: &Path) {
    if let Err(error) = TrustStore::open().trust(folder) {
        crate::diag::report("trusting a folder", error);
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
