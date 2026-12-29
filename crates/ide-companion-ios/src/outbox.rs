//! The prompts sent from this iPhone that have no receipt yet (E411), kept in a file so a relaunch sends them again
//! under their ids; the outbox itself and the deliverer's decisions are `ide_companion`'s (E423), this module names
//! where the file lives and what a run holds of it; `prompts` reads and writes it, `deliver` sends it.

pub(crate) mod damaged;
pub(crate) mod files;
pub(crate) mod going;
#[cfg(target_os = "ios")]
mod held;

use std::path::PathBuf;

#[cfg(target_os = "ios")]
pub(crate) use held::{Added, Deliveries, Outcome, Store, Watcher};
#[cfg(target_os = "ios")]
pub(crate) use ide_companion::outbox::{Entry, Landing, Note, Outbox, Writes};

/// Where the outbox is kept: with the app's data, which iOS does not clear like its caches.
pub(crate) fn path() -> Option<PathBuf> {
    Some(data()?.join("outbox.json"))
}

/// Where the images of prompts are kept until the Mac has them: with the app's data, not the temporary folder.
pub(crate) fn images_folder() -> Option<PathBuf> {
    Some(data()?.join("outbox-images"))
}

fn data() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_outbox_and_its_images_live_with_the_app_s_data() {
        assert!(super::path().is_some_and(|path| path.ends_with("Library/Application Support/outbox.json")));
        assert!(super::images_folder().is_some_and(|path| path.ends_with("Library/Application Support/outbox-images")));
    }
}
