//! Which folders the user trusts, as the server asks and changes it.

use std::path::Path;
#[cfg(any(test, feature = "testing"))]
use std::path::PathBuf;

#[cfg(any(test, feature = "testing"))]
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;

use crate::kept::resolved;

/// Where trust is kept: `trust.json`, which the server alone writes (E382), or a stand-in in tests.
pub trait Trust: Send + Sync {
    fn is_trusted(&self, folder: &Path) -> bool;
    fn trust(&self, folder: &Path) -> Result<(), Explained>;
    fn revoke(&self, folder: &Path) -> Result<(), Explained>;
    /// Whether `folder` holds far more than a project, such as a home folder, so it is never trusted as a whole.
    fn too_broad(&self, folder: &Path) -> bool {
        ide_project::trust::too_broad(&resolved(folder), &resolved(&ide_core::paths::home()))
    }
}

/// The trust file in the data folder.
pub struct OnDisk;

impl Trust for OnDisk {
    fn is_trusted(&self, folder: &Path) -> bool {
        ide_project::TrustStore::open().is_trusted(folder)
    }

    fn trust(&self, folder: &Path) -> Result<(), Explained> {
        ide_project::TrustStore::open()
            .trust(folder)
            .map_err(|error| Explained::of(&error))
    }

    fn revoke(&self, folder: &Path) -> Result<(), Explained> {
        (ide_project::TrustStore::open().revoke(folder))
            .map(|_| ())
            .map_err(|error| Explained::of(&error))
    }
}

/// Trust kept in memory for tests: a folder is trusted when it or one above it was.
#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
pub struct Remembered(std::sync::Mutex<Vec<PathBuf>>);

#[cfg(any(test, feature = "testing"))]
impl Trust for Remembered {
    fn is_trusted(&self, folder: &Path) -> bool {
        self.0
            .lock_ignoring_poison()
            .iter()
            .any(|root| folder.starts_with(root))
    }

    fn trust(&self, folder: &Path) -> Result<(), Explained> {
        self.0.lock_ignoring_poison().push(folder.to_path_buf());
        Ok(())
    }

    fn revoke(&self, folder: &Path) -> Result<(), Explained> {
        self.0.lock_ignoring_poison().retain(|root| root != folder);
        Ok(())
    }
}
