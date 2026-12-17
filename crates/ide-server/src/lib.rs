//! Dango's server without a window (docs/phase-22.md): the [`Hub`] owns the work that outlives the app, [`serve`]
//! answers clients at the socket of `ide-wire`, and [`Client`] is how the app, the command line and the ssh bridge
//! talk to it. On the Mac the server app adds its menu bar item around this crate; on Linux `ide-server serve` runs it
//! as it is.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod agents;
pub mod attach;
pub mod bridge;
mod client;
pub mod cloud;
mod connection;
pub mod factory;
pub mod grant;
mod hub;
mod journal;
pub mod net;
mod serve;
pub mod tabs;
mod terminals;
mod workspaces;

pub use client::{AskError, CallError, Client, ConnectError, SessionOutcome, TabChange, TabOpening};
pub use hub::{Ending, Hub};
pub use serve::serve;

/// The variable that names the bundle id whose data folder the server serves, as the app that starts it sets it, so a
/// debug build's server keeps to the debug build's data.
pub const BUNDLE_ID_VAR: &str = "IDE_SERVER_BUNDLE_ID";

/// The server's own state, which only it writes (E294): the workspaces and tabs it keeps for when the app is gone.
pub fn state_file() -> std::path::PathBuf {
    ide_core::paths::data_dir().join("server-state.json")
}

/// The variable that moves the server's data under another home folder, as self-tests set it for the app too.
pub const HOME_VAR: &str = "IDE_SELFTEST_HOME";

/// Tells the executable at `path` from another build: its size and when it was written.
pub fn build_stamp(path: &std::path::Path) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return String::new();
    };
    let written = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    format!("{}-{written}", meta.len())
}

/// How long a self-test's server waits without a client before it ends: longer than its app takes to launch again, as
/// scenarios that quit or crash and then launch once more do.
const SELFTEST_IDLE: std::time::Duration = std::time::Duration::from_secs(30);

/// Lets `hub` end on its own once idle when it serves a self-test's home, so no run leaves a server behind.
pub fn end_when_idle_in_selftests(hub: &std::sync::Arc<Hub>) {
    if std::env::var_os(HOME_VAR).is_some() {
        hub.end_when_idle(SELFTEST_IDLE);
    }
}

/// Where the server of this data folder listens: `server` in the data folder, or in the temporary folder when that
/// path is too long for a socket.
pub fn endpoint() -> ide_wire::Endpoint {
    let data = ide_core::paths::data_dir();
    // Self-tests run apps of several homes at once, so the fallback names the data folder it stands for.
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&data, &mut hasher);
    // The data folder's hash, not the bundle id, keeps the fallback short enough for a socket below `/var/folders`.
    let fallback = ide_process::sandbox::user_temp_dir().join(format!(
        "{}{:012x}",
        ide_process::sandbox::SERVER_FALLBACK_PREFIX,
        std::hash::Hasher::finish(&hasher) >> 16
    ));
    ide_wire::Endpoint::new(&data.join("server"), &fallback)
}
