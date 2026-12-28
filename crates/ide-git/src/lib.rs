//! git for the app, through the `git` program: repositories, status, diffs, staging down to single hunks, commits,
//! remotes, branches and tags, the history as a graph or of a single file with what each commit changed, the stash,
//! worktrees and bringing work over by merge, cherry-pick or revert.
//!
//! [`forge`] reads which CI service and host a remote URL names, and [`permalink`] links lines of a file or a commit
//! on the remote's web pages (E364), both without running git.
//!
//! [`panel`] is what the app's Git panel decides without AppKit: its rows, the commit graph and its words for git's
//! errors; [`ThreadTree`] and [`TreeState`] describe the worktree of an AI thread or a work order.
//!
//! git runs code a repository controls: hooks, `core.fsmonitor`, filters, diff drivers, `core.sshCommand` and more
//! from its configuration. So every way into a repository, [`Git::discover`] and [`Git::init`], takes a [`Policy`]
//! the caller chooses: [`Policy::Untrusted`] runs every command neutralised, as [`untrusted`] describes;
//! [`Policy::Trusted`] runs git as the user's own git would, hooks included, and so only where the user trusts the
//! folder (E22). Nothing of the features below knows a policy; they are for trusted folders only.
//!
//! Behind features, off unless the app switches them on: `checkpoints` takes checkpoints of a folder before an
//! agent's turn; `secrets` is the secrets check before commits and of any text before it leaves the Mac
//! (`Git::scan_text`) and the checked text a model gets to write a commit message; `orders` makes, reads, takes over
//! and removes the worktrees of threads and work orders (`thread_trees`, B45a), snapshots every ref for the ref watch
//! (E173), and has the private git folder git inside a gate's sandbox reads instead of the repository's (E187).
//!
//! For the orchestrator of work orders (phase 13) there are also: [`Git::unattended`], git without the repository's
//! hooks, with a given environment and a deadline (E192); [`Repository::full_diff`], [`Repository::changes_between`]
//! and [`Repository::branch_head`] to compare and verify.
//!
//! In a remote workspace git runs on its server (E212): [`Git::there`] gives the git whose every command runs there
//! through a [`Server`] the app hands over, with the paths of the copy turned into paths there and back; [`Where`]
//! says for a folder where git runs, and a local git refuses a folder of a copy.
//!
//! Every call blocks until git ends and so belongs on a worker thread, never the main thread. Every process runs
//! through the supervisor as `Kind::Git` with the login shell's environment. Operations that throw work away for good
//! are reached through [`Repository::destructive`], so the app can ask for the user's approval before each (E27).
//!
//! The layers, each naming only those before it: what a push did, `error`, paths and git's own words; `on_server`, the
//! files there and here, `config_hooks`, [`untrusted`] and `anchor`; `run`, one git process with every guard; `hooks`
//! and `repo`; then the operations on a repository.

#![forbid(unsafe_code)]

mod agreed;
mod anchor;
mod as_text;
mod blame;
mod branch;
mod changed;
#[cfg(feature = "checkpoints")]
mod checkpoint;
mod commit;
mod config_hooks;
mod conflict;
mod destructive;
mod diff;
mod error;
mod file_history;
mod files;
pub mod forge;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
#[cfg(feature = "orders")]
mod gate_dir;
mod git_output;
mod history;
mod hooks;
mod id;
mod integrate;
#[cfg(feature = "secrets")]
mod message;
mod on_server;
mod one_commit;
mod operation;
pub mod panel;
mod path;
pub mod permalink;
mod published;
mod pushed;
#[cfg(feature = "orders")]
mod refs;
mod remote;
mod repo;
mod run;
#[cfg(feature = "secrets")]
mod secrets;
mod staging;
mod stash;
mod status;
mod thread_tree;
#[cfg(feature = "orders")]
pub mod thread_trees;
pub mod untrusted;
mod worktree;

pub use agreed::{PushDestination, contents_mark, push_destination};
pub use blame::{Blame, BlameCommit, HeadAndIndex};
pub use branch::{Branch, BranchHead, Commit};
pub use changed::ChangedFile;
#[cfg(feature = "checkpoints")]
pub use checkpoint::{
    Checkpoint, CheckpointKind, CheckpointThread, Checkpoints, Created, Prune, Rejection, Restore, RestoreOptions,
    Restored, parts_of, per_hunk,
};
pub use commit::CommitOptions;
pub use conflict::{ConflictStages, conflict_stages, stage_content};
pub use destructive::Destructive;
pub use diff::{Change, DiffSource, FileDiff, Hunk, Line, LineKind};
pub use error::{Error, Result};
pub use file_history::{FileCommit, FileHistory};
#[cfg(feature = "orders")]
pub use gate_dir::GateGitDir;
pub use history::{CommitChanges, uncommitted_lines};
pub use id::CommitId;
#[cfg(feature = "secrets")]
pub use message::{CheckedRequest, MessageRequest, Place, RequestFinding, RequestScan, SUBJECTS};
pub use on_server::{Job, Ran, Server, Where};
pub use one_commit::{OneCommit, Tagged};
pub use operation::{Operation, Picked};
pub use published::{Published, on_upstream, published};
pub use pushed::{PushFlag, PushedRef};
#[cfg(feature = "orders")]
pub use refs::{RefChange, RefChanges, RefKind, RefSnapshot};
pub use remote::{FetchOptions, Progress, PullMode, PullOptions, PushOptions, PushOutcome, Remote};
pub use repo::{Repository, asking};
pub use run::{Cancel, Git};
#[cfg(feature = "secrets")]
pub use secrets::{Finding, FrozenRules, SecretScan};
pub use staging::delete_untracked;
pub use stash::{Applied, Stash, StashApply, StashOptions, Stashes, Unstash};
pub use status::{
    BranchStatus, Conflict, EntryKind, FileState, MOST_SCOPED_PATHS, Status, StatusEntry, StatusOptions, Submodule,
    Untracked, status_of_paths,
};
pub use thread_tree::{ThreadTree, TreeState};
pub use untrusted::Policy;
pub use worktree::Worktree;
