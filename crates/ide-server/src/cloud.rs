//! The server's state as the iPhone sees it through iCloud, which the server app on a Mac writes with its own CloudKit
//! container (stage 5); a Linux server keeps its workspaces here for the iPhone that reaches it directly (E304).

pub(crate) mod born;
pub(crate) mod bridge;
pub(crate) mod carry;
pub(crate) mod catalogue;
mod changes;
pub(crate) mod ci;
mod files;
pub(crate) mod fresh;
mod git;
pub(crate) mod images;
mod list;
pub(crate) mod modes;
pub(crate) mod names;
pub(crate) mod once;
pub(crate) mod open;
pub(crate) mod orders;
pub(crate) mod prompted;
pub(crate) mod revisions;
pub(crate) mod saved;
pub(crate) mod settings;
pub(crate) mod snapshot;
pub(crate) mod state;
mod store;
pub(crate) mod view;

#[cfg(test)]
mod e2e;

pub use store::{Cadence, Error, Found, Save, Store};

use std::sync::Arc;

use crate::hub::Hub;

/// The id the iPhone knows the workspace of `folder` by on the server whose ids start with `prefix`.
pub fn shown_id(prefix: &str, folder: &std::path::Path) -> String {
    let ids = state::Ids {
        prefix: prefix.to_owned(),
    };
    ids.workspace(folder)
}

/// Keeps the workspaces in the server's state file; the server app on a Mac starts the bridge to iCloud itself
/// (`crate::bridge::start`).
pub fn start(hub: &Arc<Hub>) {
    hub.keep_tabs(crate::state_file());
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_mac_names_a_workspace_by_the_id_the_snapshot_shows() {
        let folder = Path::new("/home/dev/app");
        let ids = state::Ids { prefix: "s1".into() };
        assert_eq!(shown_id("s1", folder), ids.workspace(folder));
        assert_ne!(shown_id("s1", folder), shown_id("s1", Path::new("/home/dev/other")));
    }
}
