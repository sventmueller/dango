//! What runs around an agent session without a window (E291, docs/phase-22.md): the decision that a session finished
//! (E285), the release of an idle Claude CLI, the notices that tell the user, and with the feature `checkpoints` the
//! store of a folder's checkpoints, with `companion` git's diffs as the iPhone shows them, and the registry as a tab reaches it ([`reach`]). The agent tab uses it for the app's own registry, the server for its sessions.

#![forbid(unsafe_code)]

#[cfg(feature = "checkpoints")]
pub mod checkpoints;
#[cfg(feature = "companion")]
pub mod diff;
#[cfg(feature = "files")]
pub mod files;
pub mod finish;
#[cfg(feature = "companion")]
pub mod git;
#[cfg(feature = "companion")]
pub mod notices;
pub mod notify;
pub mod parking;
#[cfg(feature = "companion")]
pub mod pictures;
pub mod reach;
#[cfg(feature = "companion")]
pub mod spoken;
#[cfg(feature = "checkpoints")]
pub mod turn_review;
