//! A command that asks for more than the thread's sandbox gives (E359): the network, folders to write in besides the
//! project, and why. It always asks the user, who may allow it once or grant exactly these rights for the rest of the
//! thread; a work order's sandbox is never widened.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Rights beyond the thread's sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Grant {
    /// Whether the command reaches the network.
    pub network: bool,
    /// The folders it writes in besides the project and the allowed folders, resolved.
    pub paths: Vec<PathBuf>,
}

impl Grant {
    /// Whether the grant gives nothing.
    pub fn is_empty(&self) -> bool {
        !self.network && self.paths.is_empty()
    }

    /// Whether `grants` together give every right of this one: the network where it asks for it, and each folder
    /// inside one they name.
    pub(crate) fn within(&self, grants: &[Grant]) -> bool {
        let inside = |path: &Path| {
            grants
                .iter()
                .any(|g| g.paths.iter().any(|granted| path.starts_with(granted)))
        };
        (!self.network || grants.iter().any(|g| g.network)) && self.paths.iter().all(|path| inside(path))
    }
}

/// What a command asks for beyond the sandbox, with the reason the model gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Widen {
    pub grant: Grant,
    pub reason: Option<String>,
}
