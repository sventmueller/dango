//! The self-test's hooks of `settings_sync.rs`.

use super::*;

/// The folder and this Mac's id, for the self-test.
pub(crate) fn sync_folder_and_device() -> (PathBuf, String) {
    (folder(), device_id().unwrap_or_default())
}
