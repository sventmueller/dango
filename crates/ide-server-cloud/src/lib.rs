//! The iPhone's side of Dango's server (docs/phase-22.md, stage 5): the server's state as the iPhone sees it
//! ([`snapshot`], [`threads`], [`view`]), its commands and what carries them out ([`commands`]), and the two ways they
//! travel, iCloud ([`bridge`]) over a [`Store`] of the server app and a paired connection ([`direct`]). It reaches the
//! server around it through [`Host`] alone.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod behind;
pub mod bridge;
pub mod catalogue;
mod changes;
pub mod ci;
pub mod commands;
pub mod companion;
pub mod direct;
mod files;
mod forward;
mod git;
pub mod host;
pub mod ids;
pub mod images;
pub mod list;
mod modes;
pub mod names;
pub mod open;
mod opened_by;
pub mod orders;
pub mod outcome;
pub mod prompt_lines;
pub mod run_once;
mod saved;
pub mod settings;
mod slow_cache;
pub mod snapshot;
mod stable_hash;
pub mod store;
mod terminal_tail;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod threads;
pub mod view;

pub use host::Host;
pub use store::{Cadence, Error, Found, Save, Store};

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
