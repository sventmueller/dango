//! The environment an agent starts with in a folder, of this Mac or of a remote workspace's machine.

use std::path::Path;
use std::time::Duration;

/// The login shell's environment for a session in `folder`, as the machine of a remote workspace has it, waiting at
/// most `wait` for the login shell.
pub(crate) fn environment_for(folder: &Path, wait: Duration) -> Vec<(String, String)> {
    ide_remote::registry::environment(folder, ide_ui_common::workspace_host::environment(wait))
}

/// `environment_for` with what the folder's direnv or mise files add (E376), for the agent a session starts; may run
/// those tools, so only off the main thread; `cancel` stops them, as when the tab closes before its session starts.
pub(crate) fn session_environment(folder: &Path, wait: Duration, cancel: &ide_core::Cancel) -> Vec<(String, String)> {
    ide_remote::registry::environment(
        folder,
        ide_ui_common::workspace_host::environment_in(folder, wait, Some(cancel)),
    )
}
