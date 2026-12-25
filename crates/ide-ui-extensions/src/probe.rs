//! What the self-test does with extensions beside the page.

use std::path::PathBuf;

use ide_extensions::{ExtensionId, Source, Version};

use crate::state::State;

/// Installs `version` of the extension `id` from the gallery, as a press on its button does; whether both are names.
pub fn install_from_gallery(state: &State, id: &str, version: &str) -> bool {
    let (Some(id), Some(version)) = (ExtensionId::new(id), Version::new(version)) else {
        return false;
    };
    state.install(Some(id.clone()), Source::Gallery { id, version });
    true
}

/// Installs the package in `folder`, as choosing it in the open panel does.
pub fn install_from_folder(state: &State, folder: PathBuf) {
    state.install(None, Source::Folder(folder));
}
