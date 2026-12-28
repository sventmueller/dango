//! CI for the app (E12): GitHub Actions, GitLab CI and the Actions of Forgejo and Gitea for a repository's remote, on
//! github.com, gitlab.com, codeberg.org, gitea.com and servers of one's own, also under a path or on another port.
//!
//! - [`candidates`] reads which service a remote URL belongs to and where its API is, with the user's [`HostRule`]s
//!   for hosts whose name does not tell; [`locate`] asks the API which split of a self-managed GitLab's path is the
//!   instance and which the project.
//! - [`Auth`] finds a token strictly per host: the app's keychain entry, then `gh` or `glab`, then the login shell's
//!   environment; [`Auth::save`] keeps one the user typed, [`Auth::save_grant`] one from signing in through the
//!   browser ([`oauth`]: GitHub's device flow, GitLab's authorization code with PKCE), per host and account, and
//!   [`Auth::fresh`] renews it before it expires.
//! - [`FolderCi`] is one folder's CI without a window, for whoever answers the iPhone: the runs of HEAD, where they
//!   stand, a job's log and re-running; a server without a token hears how the host signs in ([`SignIn`]).
//! - [`panel`] is what the app's CI panel decides without a window (E98): its phase, the rows, and when to read again.
//! - [`permalink`] links lines of a file or a commit on the remote's web pages, also beyond these services (E364).
//! - [`Client`] reads runs of a commit or branch, their jobs, steps and logs, re-runs failed jobs, single jobs or whole
//!   runs, starts manual jobs (GitHub: approves waiting deployments) and new runs, cancels, and lists open merge
//!   requests and issues ([`Item`]), one issue or the open issues of a label with text and labels ([`Issue`]), with
//!   paging, rate limits and typed [`Error`]s; [`log`] makes logs readable and
//!   cuts out the failure for an agent. [`LabelEvidence`] tells who set an issue's label last, what they may do now and
//!   whether title and text changed since (E600), [`Account`] what the token's own account may do. [`manual_workflows`] finds the workflow files a checkout may start by hand.
//! - On the user's click only (E177), [`Client`] also opens a merge request (pull request) from a branch, comments on an
//!   issue, finds either again by a marker in its text, and reads where a branch points on the service; a token
//!   without the rights for it fails with [`Error::MissingScope`].
//!
//! Every call blocks until the network answers and so belongs on a worker thread. Calls go through a [`Transport`]:
//! [`Network`] in the app, [`Recorded`] answers in tests, which never touch the network or the keychain. The project's
//! remote decides where requests go, so the app uses this crate only in folders the user trusts (E22).

#![forbid(unsafe_code)]

mod api;
mod auth;
mod client;
mod error;
mod evidence;
mod folder;
mod gitea;
mod github;
mod gitlab;
mod http;
mod kept;
pub mod log;
mod model;
pub mod oauth;
pub mod panel;
mod renewal;
pub mod wire;
mod write;

pub use api::Client;
pub use auth::{
    Auth, Commands, Credential, Keychain, Memory, Printed, SaveError, SecretError, SecretStore, SignIn, Source,
    Supervised, is_public_host, product_client, signs_in_by_browser,
};
pub use client::locate;
pub use error::{Error, Result};
pub use evidence::{Account, Changed, LabelEvidence, LabelSet, Standing};
pub use folder::{FolderCi, Listed, LogTail, Unavailable};
pub use forge::{Forge, HostRule, Kind, Place, RemoteUrl, candidates};
pub use http::{Method, Network, Recorded, Request, Response, Transport, now};
pub use ide_git::{forge, permalink};
pub use model::{Issue, Item, Job, Run, Stage, State, Step, Workflow, manual_workflows, seconds, stages};
pub use renewal::Unsaved;

/// The user's [`HostRule`]s as [`HostRule::entry`] writes them. Only the user sets them: a project could otherwise
/// send a token elsewhere.
pub const CI_HOSTS: ide_core::settings::Key<Vec<String>> =
    ide_core::settings::Key::user("ciHosts", ide_core::settings::Sharing::Shared, Vec::new);
