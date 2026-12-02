//! A Claude session in a remote workspace (E25), whose transcript the CLI keeps on the machine there and
//! `ide_session::history::rebuild_remote` reads back.

use std::path::Path;
use std::time::Duration;

/// How long a tab that opens again waits for its workspace's connection, which may still ask for a password.
pub(crate) const WAIT_FOR_CONNECTION: Duration = Duration::from_secs(120);

/// Whether a session in `cwd` runs on another machine.
pub(crate) fn is_remote(cwd: &Path) -> bool {
    term_remote::registry::bin_for(cwd).is_some()
}
