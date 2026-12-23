//! The self-test's hooks of `project.rs`.

use super::*;

/// Takes the trust in `folder` back, so a self-test can open an AI tab without its agent starting.
pub(crate) fn distrust(folder: &Path) {
    if let Err(error) = TrustStore::open().revoke(folder) {
        crate::diag::report("taking back the trust in a folder", error);
    }
}

/// How the name of a folder ends that a scenario opens to see its window before the folder is there.
const LATE: &str = "-late";

/// How long a window waits for `folder`: a scenario looks at a folder right after it opens it, so until it is there,
/// but not at all for one named for coming late.
pub(super) fn patience(folder: &Path) -> std::time::Duration {
    let late = (folder.file_name()).is_some_and(|name| name.to_string_lossy().ends_with(LATE));
    std::time::Duration::from_secs(if late { 0 } else { 2 })
}
