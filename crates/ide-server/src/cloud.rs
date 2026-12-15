//! The server's state as the iPhone sees it through iCloud, which the server app on a Mac writes with its own CloudKit
//! container (stage 5); a Linux server keeps its workspaces here for the iPhone that reaches it directly (E304).

pub(crate) mod bridge;
pub(crate) mod carry;
pub(crate) mod catalogue;
mod changes;
pub(crate) mod ci;
mod files;
pub(crate) mod fresh;
mod git;
pub(crate) mod images;
mod open;
pub(crate) mod orders;
pub(crate) mod saved;
pub(crate) mod settings;
pub(crate) mod snapshot;
pub(crate) mod state;
mod store;
pub(crate) mod view;

pub use store::{Cadence, Error, Found, Save, Store};

use std::sync::Arc;

use crate::hub::Hub;

/// The id the iPhone knows the workspace in `folder`, relative to the home folder, by on this server.
pub fn held_id(folder: &std::path::Path) -> String {
    let ids = state::Ids {
        prefix: state::prefix(),
    };
    ids.workspace(&ide_core::home().join(folder))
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
    fn a_held_folder_is_known_by_the_id_of_its_place_below_the_home_folder() {
        let below_home = ide_core::home().join("projects/app");
        let id = held_id(Path::new("projects/app"));
        assert_eq!(id, held_id(&below_home), "an absolute folder names itself");
        let ids = state::Ids {
            prefix: state::prefix(),
        };
        assert_eq!(
            id,
            ids.workspace(&below_home),
            "the snapshot's id of the kept workspace"
        );
        assert_ne!(id, held_id(Path::new("projects/other")));
    }
}
