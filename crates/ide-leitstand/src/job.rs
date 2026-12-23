//! One run of a gate or setup command: what it runs, where, and what it reads.

use std::path::{Path, PathBuf};

use ide_core::Cancel;
use ide_factory::effect::SandboxRun;

use super::not_run::NotRun;
use super::{freeze, git, siblings};

/// One run of a gate or setup command.
pub(super) struct Job {
    pub(super) run: SandboxRun,
    pub(super) worktree: PathBuf,
    /// The run's own folder, for its temporary files.
    pub(super) folder: PathBuf,
    /// Its folder for pictures, outside the worktree.
    pub(super) images: Option<PathBuf>,
    /// The repository's shared git folder, which git in a linked worktree reads.
    pub(super) common_dir: Option<PathBuf>,
    /// The folders of path dependencies beside the repository, which the build reads through the links beside the
    /// worktree (E188).
    pub(super) dependencies: Vec<PathBuf>,
    /// The links beside the worktree that lead to them.
    pub(super) links: Vec<PathBuf>,
    /// The login shell's environment without credentials (E186).
    pub(super) env: Vec<(String, String)>,
    /// The environment of the docker command that runs its test services (E492).
    pub(super) docker: Vec<(String, String)>,
    /// The order's gitleaks rules, frozen from the main checkout (C52), which its output is cleaned with.
    pub(super) rules: ide_git::FrozenRules,
    /// The activity view's name for it.
    pub(super) label: String,
    pub(super) cancel: Cancel,
}

/// Where the commands of an order run.
#[derive(Clone)]
pub(super) struct Place {
    /// The user's working copy.
    pub(super) root: PathBuf,
    pub(super) worktree: PathBuf,
    pub(super) frozen: Option<PathBuf>,
    /// The run's own folder.
    pub(super) folder: PathBuf,
}

impl Job {
    /// The job that runs `run` at `place`, with the worktree's repository, or why there is none; reads the disk.
    pub(super) fn at(
        place: Place,
        run: SandboxRun,
        images: Option<PathBuf>,
        label: String,
        cancel: Cancel,
        login: &[(String, String)],
    ) -> Result<(Job, ide_git::Repository), NotRun> {
        let main = git::open(&place.root, login)?;
        Job::within(&main, place, run, images, label, cancel, login)
    }

    /// [`Job::at`] for a repository that is open already.
    pub(super) fn within(
        main: &git::Repos,
        place: Place,
        run: SandboxRun,
        images: Option<PathBuf>,
        label: String,
        cancel: Cancel,
        login: &[(String, String)],
    ) -> Result<(Job, ide_git::Repository), NotRun> {
        let copy = git::open_in(main, &place.worktree)?;
        let job = Job {
            env: ide_process::order_env::for_orders(login, &[]),
            docker: docker_env(login),
            rules: rules(place.frozen.as_deref(), &place.root)?,
            common_dir: Some(copy.common_dir().to_path_buf()),
            dependencies: siblings::targets(&place.root),
            links: siblings::links(&place.root, &place.worktree),
            images,
            worktree: place.worktree,
            folder: place.folder,
            run,
            label,
            cancel,
        };
        Ok((job, copy))
    }
}

/// The environment of the docker command: an order's, with what says which daemon the user works with.
pub(super) fn docker_env(login: &[(String, String)]) -> Vec<(String, String)> {
    ide_process::order_env::for_orders(login, &["DOCKER_HOST", "DOCKER_CONTEXT", "DOCKER_CONFIG"])
}

/// The gitleaks rules a gate's output is cleaned with: the order's frozen ones in `frozen`, or before the order was
/// frozen, those of the main checkout at `root`, which the builder cannot reach either.
fn rules(frozen: Option<&Path>, root: &Path) -> std::io::Result<ide_git::FrozenRules> {
    freeze::frozen_rules(frozen.unwrap_or(root))
}
