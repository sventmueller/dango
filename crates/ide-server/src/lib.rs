//! Dango's server without a window (docs/phase-22.md): the [`Hub`] owns the work that outlives the app, [`serve`]
//! answers clients at the socket of `ide-wire`, and [`Client`] is how the app, the command line and the ssh bridge
//! talk to it. On the Mac the server app adds its menu bar item around this crate; on Linux `ide-server serve` runs it
//! as it is.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod accounts;
pub mod attach;
mod automation_book;
mod automations;
pub mod bridge;
mod build_stamp;
mod calls;
mod ci_hosts;
pub mod cloud;
mod connection;
pub mod factory;
mod hub;
mod launching;
#[cfg(test)]
mod net_tests;
mod origin;
mod private_data;
#[cfg(test)]
mod prompt_tests;
#[cfg(test)]
mod question_tests;
mod restart_gate;
mod serve;
mod tab_calls;
pub mod tabs;
mod work;
mod workspaces;

use ide_server_agents::{agents, sessions};
#[cfg(test)]
use ide_server_common::journal;
use ide_server_common::{clients, limits, send_order};
use ide_server_terminals as terminals;

pub use build_stamp::build_stamp;
pub use hub::{Ending, Hub};
pub use ide_server_client::{
    AskError, CallError, Client, ConnectError, Expected, Front, Question, SessionOutcome, TabChange, TabOpening, Turn,
    Turns, handover,
};
pub use ide_server_net::{self as net, grant};
pub use restart_gate::Running;
pub use serve::serve;

/// The variable that names the bundle id whose data folder the server serves, as the app that starts it sets it, so a
/// debug build's server keeps to the debug build's data.
pub const BUNDLE_ID_VAR: &str = "IDE_SERVER_BUNDLE_ID";

/// Has `hub` keep what a server without a Mac keeps itself: the agents' accounts in this machine's settings, and the
/// automations beside `file`, the server's own state, which run from now on.
pub fn serve_alone(hub: &std::sync::Arc<Hub>, file: &std::path::Path) {
    hub.accounts().keep_in(ide_core::settings::Settings::load_user());
    automations::start(hub, file.with_file_name("server-automations.json"));
}

/// The server's own state, which only it writes: the workspaces and tabs it keeps for when the app is gone.
pub fn state_file() -> std::path::PathBuf {
    ide_core::paths::data_dir().join("server-state.json")
}

/// The variable that moves the server's data under another home folder, as self-tests set it for the app too.
pub const HOME_VAR: &str = "IDE_SELFTEST_HOME";

/// How long a self-test's server waits without a client before it ends: longer than its app takes to launch again, as
/// scenarios that quit or crash and then launch once more do.
const SELFTEST_IDLE: std::time::Duration = std::time::Duration::from_secs(30);

/// Lets `hub` end on its own once idle when it serves a self-test's home, so no run leaves a server behind.
pub fn end_when_idle_in_selftests(hub: &std::sync::Arc<Hub>) {
    if std::env::var_os(HOME_VAR).is_some() {
        hub.end_when_idle(SELFTEST_IDLE);
    }
}

/// Ends the agents and other long-lived processes a server of this data folder that crashed left running, and records
/// those of this one for the next; for the process that holds the lock of [`endpoint`], as only one does.
pub fn end_what_a_crash_left() {
    let folder = ide_core::paths::data_dir().join("server-processes");
    ide_process::leftovers::record_alone(ide_process::Supervisor::global(), &folder).keep();
}

/// The folders of the data folder that hold whole projects or programs, whose files keep their own permissions behind
/// the closed folder.
const APART: [&str; 4] = ["agents", "checkpoints", "tools", "worktrees"];

/// Lets nobody but the user enter the data folder or read a file in it, also what an older version left open; for the
/// process that holds the lock of [`endpoint`]. The folder is shut when this returns, its files soon after.
pub fn keep_data_private() {
    let data = ide_core::paths::data_dir();
    let report = |done: std::io::Result<()>| {
        if let Err(error) = done {
            ide_core::diag::report("closing the data folder to others", error.to_string());
        }
    };
    report(private_data::close(&data));
    ide_core::thread::detach_or_run("server-data-private", move || {
        report(private_data::close_contents(&data, &APART));
    });
}

/// Whether systemd started this process or one above it.
pub fn runs_under_systemd() -> bool {
    std::env::var_os("INVOCATION_ID").is_some()
}

/// The user's runtime folder on Linux for a server under systemd; logind removes the folder with the user's last
/// session, and a server that outlives that would be out of reach with its socket in there.
fn runtime_dir() -> Option<std::path::PathBuf> {
    if !cfg!(target_os = "linux") || !runs_under_systemd() {
        return None;
    }
    std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from)
}

/// Listens at `endpoint`, where a server that goes, or the process a restart replaced, may hold the lock a moment
/// longer than its socket.
pub fn listen(endpoint: &ide_wire::Endpoint) -> std::io::Result<ide_wire::Listening> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match endpoint.listen() {
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse && std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            listening => return listening,
        }
    }
}

/// Where the server of this data folder listens: `server` in the data folder, or, when that path is too long for a
/// socket, in a folder of its own in the runtime folder or the temporary one.
pub fn endpoint() -> ide_wire::Endpoint {
    let data = ide_core::paths::data_dir();
    // Self-tests run apps of several homes at once, so the fallback names the data folder it stands for.
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&data, &mut hasher);
    // The data folder's hash, not the bundle id, keeps the fallback short enough for a socket below `/var/folders`.
    let name = format!(
        "{}{:012x}",
        ide_process::sandbox::SERVER_FALLBACK_PREFIX,
        std::hash::Hasher::finish(&hasher) >> 16
    );
    let fallback = ide_process::sandbox::user_temp_dir().join(&name);
    ide_wire::Endpoint::new(&data.join("server"), &fallback)
        .with_runtime(runtime_dir().map(|runtime| runtime.join(&name)))
}
