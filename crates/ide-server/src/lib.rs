//! Dango's server without a window (docs/phase-22.md): the [`Hub`] owns the work that outlives the app, [`serve`]
//! answers clients at the socket of `ide-wire`, and [`Client`] is how the app, the command line and the ssh bridge
//! talk to it. On the Mac the server app adds its menu bar item around this crate; on Linux `ide-server serve` runs it
//! as it is.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod accounts;
pub mod attach;
mod automation_book;
mod automation_rights;
mod automations;
pub mod bridge;
mod build_stamp;
mod calls;
mod central;
mod central_book;
mod ci_hosts;
pub mod cloud;
mod connection;
mod connectors;
pub mod factory;
mod factory_host;
mod facts;
mod home;
mod hub;
mod keeping;
mod known_services;
mod launching;
mod limited;
mod linked;
mod linked_book;
mod mac_control;
mod mac_control_book;
mod mac_sources;
mod mac_sources_book;
mod models;
#[cfg(test)]
mod net_tests;
mod origin;
mod own_app;
mod private_data;
mod programs;
#[cfg(test)]
mod prompt_tests;
mod proven;
#[cfg(test)]
mod question_tests;
mod restart_gate;
mod serve;
mod tab_calls;
pub mod tabs;
mod tool_book;
mod tool_proofs;
pub mod tools;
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
#[doc(hidden)]
pub use limited::inside;
pub use restart_gate::Running;
pub use serve::serve;

/// The variable that names the bundle id whose data folder the server serves, as the app that starts it sets it, so a
/// debug build's server keeps to the debug build's data.
pub const BUNDLE_ID_VAR: &str = "IDE_SERVER_BUNDLE_ID";

/// Has `hub` keep what a server without a Mac keeps itself, the agents' accounts in this machine's settings.
pub fn serve_alone(hub: &Hub) {
    hub.accounts().keep_in(ide_core::settings::Settings::load_user());
}

/// Has `hub` keep its automations beside `file`, the server's own state, and run them from now on.
pub fn keep_automations(hub: &std::sync::Arc<Hub>, file: &std::path::Path) {
    automations::start(hub, file.with_file_name("server-automations.json"));
}

/// Has `hub` keep the services it connects for its agents beside `file`, the server's own state.
pub fn keep_connectors(hub: &std::sync::Arc<Hub>, file: &std::path::Path) {
    connectors::start(hub, &file.with_file_name("connectors"));
}

/// Has `hub` keep its keys for other servers beside `file`, the server's own state, and follow the ones it is connected
/// with.
pub fn keep_servers(hub: &std::sync::Arc<Hub>, file: &std::path::Path) {
    let folder = file.with_file_name("server-links");
    linked::start(hub, &folder, connectors::secrets(&folder));
}

/// Gives `hub` its central workspace, kept beside `file`, the server's own state; for the user's own server on a Mac.
pub fn keep_central(hub: &std::sync::Arc<Hub>, file: &std::path::Path) {
    central::start(hub, file, true);
}

/// Lets `hub` take in the central workspace of another server, kept beside `file` then; for a server that has none of its
/// own.
pub fn await_central(hub: &std::sync::Arc<Hub>, file: &std::path::Path) {
    central::start(hub, file, false);
}

/// Lets the central workspace of `hub` read the user's messages, calendar, reminders and contacts through `helper`; only
/// where `file` is the state of the user's one server.
pub fn keep_mac_sources(hub: &Hub, file: &std::path::Path, helper: std::sync::Arc<dyn ide_mac_sources::Helper>) {
    mac_sources::start(hub, file, helper);
}

/// Lets agents use other apps of the user's Mac through `helper`, once the user switched it on.
pub fn keep_mac_control(hub: &Hub, file: &std::path::Path, helper: std::sync::Arc<dyn ide_mac_control::Helper>) {
    mac_control::start(hub, file, helper);
}

/// [`keep_mac_control`] with artificial apps and what agents did there, for the server of a self-test alone.
#[doc(hidden)]
pub fn keep_stand_in_mac_control(hub: &Hub, helper: std::sync::Arc<dyn ide_mac_control::Helper>) {
    if std::env::var_os(HOME_VAR).is_some() {
        let book = hub.mac_control();
        book.keep(helper, std::sync::Arc::new(ide_secrets::Memory::default()));
        mac_control::make_up(book);
    }
}

/// [`keep_mac_sources`] with artificial ones and a waiting `draft`, for the server of a self-test alone.
#[doc(hidden)]
pub fn keep_stand_in_mac_sources(
    hub: &Hub,
    helper: std::sync::Arc<dyn ide_mac_sources::Helper>,
    draft: ide_mac_sources::draft::MessageDraft,
) {
    if std::env::var_os(HOME_VAR).is_some() {
        hub.mac_sources()
            .keep(helper, std::sync::Arc::new(ide_secrets::Memory::default()));
        hub.mac_sources().add_draft(draft);
    }
}

#[doc(hidden)]
pub use central::READ_PDF;
pub use home::HOME_VAR;
#[doc(hidden)]
pub use limited::{FILES as LIMITED_FILES, serve_files as serve_limited_files};

/// The server's own state, which only it writes: the workspaces and tabs it keeps for when the app is gone.
pub fn state_file() -> std::path::PathBuf {
    ide_core::paths::data_dir().join("server-state.json")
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
    let runtime = runtime_dir().map(|runtime| runtime.join(ide_wire::Endpoint::fallback_name(&data)));
    ide_wire::Endpoint::of_data(&data).with_runtime(runtime)
}
