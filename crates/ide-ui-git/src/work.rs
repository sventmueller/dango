//! Where git runs: one app-wide `Git` once the login shell's environment is known, a lane for local work and threads
//! for work that may take minutes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_core::lane::Lane;
use ide_git::{Git, Policy, Repository, Where};
use ide_process::Supervisor;
use ide_ui_common::util::main_soon;

/// Local git work, one job at a time, so that a status read after a change sees it.
static LOCAL: Lane = Lane::with_start("ide-git", 1, 64, ide_core::priority::utility);

static GIT: OnceLock<Git> = OnceLock::new();

/// How long the first job waits for the login shell's environment before it gives up for this time.
const ENVIRONMENT_WAIT: Duration = Duration::from_secs(30);

/// The app's git; waits for the login shell's environment, so only for worker threads. `None` while it is not known.
pub fn git() -> Option<Git> {
    if let Some(git) = GIT.get() {
        return Some(git.clone());
    }
    let environment = ide_ui_common::workspace_host::environment(ENVIRONMENT_WAIT);
    if environment.is_empty() {
        return None;
    }
    let environment = for_selftest(environment);
    Some(GIT.get_or_init(|| Git::new(Supervisor::global(), environment)).clone())
}

/// What a read of a folder is of: git under a policy, on this Mac or a server. What was read under another one is no
/// answer any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Source {
    policy: Policy,
    place: Placed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Placed {
    Here,
    /// The folder on the server, once it is known.
    There(Option<PathBuf>),
    Waits,
}

impl Default for Source {
    fn default() -> Source {
        Source {
            policy: Policy::Untrusted,
            place: Placed::Waits,
        }
    }
}

/// How git reaches a repository: under which policy, and where it runs (E212).
#[derive(Debug, Clone)]
pub(crate) struct At {
    pub(crate) policy: Policy,
    pub(crate) place: Where,
}

impl At {
    /// What a read of `root` this way is of.
    pub(crate) fn source(&self, root: &Path) -> Source {
        Source {
            policy: self.policy,
            place: match &self.place {
                Where::Here => Placed::Here,
                Where::There(server) => Placed::There(server.there(root)),
                Where::Waits => Placed::Waits,
            },
        }
    }

    /// The git for the repository at `root`; none while the user has not let its remote workspace run anything there.
    pub(crate) fn git(&self, root: &Path) -> ide_git::Result<Git> {
        let git = git().ok_or(ide_git::Error::GitMissing)?;
        git.at(&self.place).ok_or_else(|| ide_git::Error::NotARepository {
            path: root.to_path_buf(),
        })
    }

    /// The repository `root` lies in.
    pub(crate) fn discover(&self, root: &Path) -> ide_git::Result<Repository> {
        self.git(root)?.discover(root, self.policy)
    }
}

#[cfg(not(feature = "selftest"))]
fn for_selftest(environment: Vec<(String, String)>) -> Vec<(String, String)> {
    environment
}

/// Runs `work` on the git lane and hands its result to `done` on the main thread, `None` if it panicked; false when
/// the lane is full and nothing runs.
pub(crate) fn local<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(Option<T>) + Send + 'static,
) -> bool {
    LOCAL.ask(work, move |result| main_soon(move || done(result))).is_ok()
}

/// Runs `work` on a thread of its own, for hooks and the network, which may take minutes, and hands its result to
/// `done` on the main thread; `None` if it panicked or no thread could start.
pub(crate) fn long<T: Send + 'static, D: FnOnce(Option<T>) + Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: D,
) {
    let slot = Arc::new(Mutex::new(Some(done)));
    let theirs = slot.clone();
    let spawned = ide_core::thread::detach("ide-git-long", move || {
        ide_core::priority::set_qos(ide_core::priority::Qos::Utility);
        let result = ide_core::lane::contained(work);
        if let Some(done) = theirs.lock_ignoring_poison().take() {
            main_soon(move || done(result));
        }
    });
    if let Err(unstarted) = spawned {
        drop(unstarted.work);
        ide_core::diag::report("starting a git thread", unstarted.error);
        if let Some(done) = slot.lock_ignoring_poison().take() {
            main_soon(move || done(None));
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
