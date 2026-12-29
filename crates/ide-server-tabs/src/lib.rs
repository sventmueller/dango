//! The workspaces and their tabs without a window: the server owns the list of its workspaces (docs/phase-25.md,
//! E378), keeps it in its own `server-state.json` (E294), and Mac clients report what their windows show of it
//! (docs/phase-22.md, stage 5).
//!
//! A workspace without an id is no workspace of the list but a passing entry: a remote workspace a Mac shows from
//! another server, or the folder of something the iPhone started outside the list. It goes once nothing keeps it.
//!
//! What only a connected client knows, such as its ids, its Git summary or its unsaved files, lives beside the kept
//! state and goes with the client: without one there is no information about unsaved files.
//!
//! The agent and terminal tabs the server opened or a client registered carry an id and are the server's own
//! (docs/phase-30.md, E436): they stay over a client's going and a restart until a client closes them. A tab without
//! an id is one only a client reports. The hub opens and starts them in `ide-server`.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod apart;
mod entries;
pub mod folders;
mod kept;
pub mod opening;
pub mod place;
mod report;
mod starting;
mod state_file;
mod store;
pub mod tab_list;
mod trust;
pub mod workspace_list;

pub use apart::set_apart;
pub use kept::{ClientTab, Closed, Kept, Live, Start, Tab, Workspace, folder_name, new_id};
pub use starting::Starting;
pub use store::{KEPT_LOCK, Tabs, Unsaved};
pub use tab_list::Inserted;

#[cfg(test)]
mod tests;
