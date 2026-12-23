//! The server's state as the iPhone sees it through iCloud, which the server app on a Mac writes with its own CloudKit
//! container (stage 5); a Linux server keeps its workspaces here for the iPhone that reaches it directly (E304).

pub(crate) mod bridge;
mod changes;
pub(crate) mod ci;
pub(crate) mod commands;
pub(crate) mod companion;
pub(crate) mod direct;
mod files;
mod forward;
mod git;
mod host;
mod ids;
mod list;
pub(crate) mod modes;
pub(crate) mod names;
pub(crate) mod open;
pub(crate) mod opened_by;
pub(crate) mod orders;
pub(crate) mod prompt_lines;
pub(crate) mod revisions;
pub(crate) mod saved;
pub(crate) mod settings;
pub(crate) mod snapshot;
mod threads;

#[cfg(test)]
mod e2e;

pub(crate) use ide_server_cloud::{images, run_once, slow_cache, store, view};
pub use store::{Cadence, Error, Found, Save, Store};

pub(crate) use host::Host;

/// The id the iPhone knows the workspace of `folder` by on the server whose ids start with `prefix`.
pub fn shown_id(prefix: &str, folder: &std::path::Path) -> String {
    let ids = ids::Ids {
        prefix: prefix.to_owned(),
    };
    ids.workspace(folder)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_mac_names_a_workspace_by_the_id_the_snapshot_shows() {
        let folder = Path::new("/home/dev/app");
        let ids = ids::Ids { prefix: "s1".into() };
        assert_eq!(shown_id("s1", folder), ids.workspace(folder));
        assert_ne!(shown_id("s1", folder), shown_id("s1", Path::new("/home/dev/other")));
    }
}
