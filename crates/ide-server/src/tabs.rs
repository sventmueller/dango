//! The workspaces and their tabs, kept in `ide-server-tabs`; [`serve`] opens and starts them on the hub.

pub use ide_server_tabs::*;

pub(crate) mod serve;
