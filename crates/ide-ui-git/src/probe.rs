//! What the self-test reads from and does with a workspace's Git panel, its diff tabs and the toolbar's branch item:
//! what they show as plain data, and the actions of their controls, carried out through the code they run.

mod file_history;
#[cfg(feature = "messages")]
mod message;
mod panel;
mod stash;
#[cfg(feature = "worktrees")]
mod trees;

pub use file_history::*;
#[cfg(feature = "messages")]
pub use message::*;
pub use panel::*;
pub use stash::*;
#[cfg(feature = "worktrees")]
pub use trees::*;

pub use crate::model::HISTORY_PAGE;
pub use crate::reveal::selected_commit;
pub use crate::toolbar::{choose as toolbar_choose, seen as toolbar_seen};
pub use crate::work::isolate_git_config;
