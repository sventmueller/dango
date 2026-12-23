//! Putting the Dango server on a Linux host and taking it off again (E119, R30): the app carries a static `ide-server`
//! per processor, uploads the one the host's `uname -sm` names over the master connection with `cat >`, into the
//! state folder under the neutral id and the version with a link in `~/.local/bin`, and lets it set up its own start
//! (E296). Nothing is downloaded on the host. A newer program takes effect once the running server restarts, which
//! `restart` does with the program installed now.

use std::io;
use std::path::Path;
use std::time::Duration;

use ide_process::Ending;
use ide_process::complete::Finished;

use crate::Connection;
pub use crate::found::{Found, Server};
use crate::script::{FIND_SERVER, quote, with_server};

/// How long an upload with the server's setup may take; the program is some megabytes over a slow link.
const UPLOAD: Duration = Duration::from_secs(300);
/// The exit code of a shell that may not run a program, as in a folder mounted `noexec`.
const CANNOT_RUN: i32 = 126;

/// The Dango server running on the host, as its status tells.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Running {
    pub version: String,
    /// The work a restart would end; programs up to 1.0.48 call it and the next field otherwise.
    #[serde(rename = "work", alias = "running")]
    pub running: Vec<String>,
    /// It could not tell in time what runs in all of it.
    #[serde(default, rename = "unsure", alias = "unknown")]
    pub unknown: bool,
}

/// What became of a restart asked for only if nothing runs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdleRestart {
    /// The program installed there serves now.
    Restarted,
    /// It goes on, as this runs in it or it cannot tell.
    Busy(Running),
}

impl Running {
    /// Whether nothing runs in it that a restart would end.
    pub fn idle(&self) -> bool {
        !self.unknown && self.running.is_empty()
    }
}

/// How the server starts on the host after its setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
pub struct Setup {
    /// Whether `systemd --user` starts it.
    pub systemd: bool,
    /// Whether the user's services outlive the last logout; `None` when unknown.
    pub linger: Option<bool>,
}

impl Setup {
    /// Whether the server ends when the user's last session there does.
    pub fn ends_at_logout(&self) -> bool {
        self.systemd && self.linger == Some(false)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failed {
    /// The host may not run programs from its state folder.
    CannotRun,
    Other(String),
}

/// The script that reads the program on standard input into the folder of `version` under `id`, links it, removes
/// other versions' programs and runs its setup.
fn install_script(id: &str, version: &str) -> String {
    format!(
        concat!(
            "set -e;d=\"$HOME/.local/state/\"{id}/{version};mkdir -p \"$d\" \"$HOME/.local/bin\";",
            "t=\"$d/ide-server.$$\";cat >\"$t\";chmod 0755 \"$t\";",
            "\"$t\" version >/dev/null 2>&1||{{ r=$?;rm -f \"$t\";exit $r;}};",
            "mv -f \"$t\" \"$d/ide-server\";ln -sfn \"$d/ide-server\" \"$HOME/.local/bin/ide-server\";",
            "for o in \"$HOME/.local/state/\"{id}/*/ide-server;do [ \"$o\" = \"$d/ide-server\" ]||rm -f \"$o\";done;",
            "exec \"$d/ide-server\" setup",
        ),
        id = quote(id),
        version = quote(version),
    )
}

/// The script that stops the server, removes its start, its program and its data under `id`.
fn uninstall_script(id: &str) -> String {
    format!(
        concat!(
            "{find}if [ -n \"$_ide_server\" ];then \"$_ide_server\" stop >/dev/null 2>&1;",
            "\"$_ide_server\" uninstall >/dev/null 2>&1;fi;",
            "l=\"$HOME/.local/bin/ide-server\";",
            "case \"$(readlink \"$l\" 2>/dev/null)\" in \"$HOME/.local/state/\"{id}/*) rm -f \"$l\";; esac;",
            "rm -rf \"$HOME/.local/state/\"{id} \"$HOME/.local/share/\"{id}",
        ),
        find = FIND_SERVER,
        id = quote(id),
    )
}

/// Uploads `program`, the app's server for the host's processor, unpacked where the bundle carries it packed, as
/// version `version` under the neutral `id`, and sets up its start; blocks for up to some minutes, so run it off the
/// main thread.
pub fn install(connection: &Connection, program: &Path, id: &str, version: &str) -> Result<Setup, Failed> {
    let bytes =
        crate::packed::read(program).map_err(|error| Failed::Other(format!("{}: {error}", program.display())))?;
    let printed = run(connection, &install_script(id, version), bytes)?;
    serde_json::from_str(printed.trim()).map_err(|error| Failed::Other(format!("setup: {error}: {printed}")))
}

/// Stops and removes the server the app installed under `id`, with its data there.
pub fn uninstall(connection: &Connection, id: &str) -> Result<(), Failed> {
    run(connection, &uninstall_script(id), Vec::new()).map(drop)
}

/// The server running there, `None` where none answers; blocks, so run it off the main thread.
pub fn running(connection: &Connection) -> Result<Option<Running>, Failed> {
    let printed = run(
        connection,
        &with_server(r#""$_ide_server" status 2>/dev/null||:"#),
        Vec::new(),
    )?;
    Ok(running_of(&printed))
}

/// The server `status` printed, if it printed one.
pub(crate) fn running_of(printed: &str) -> Option<Running> {
    serde_json::from_str(printed.trim()).ok()
}

/// Ends the server running there and starts the program installed now, ending what runs in it; blocks.
pub fn restart(connection: &Connection) -> Result<(), Failed> {
    run(connection, &with_server(r#""$_ide_server" restart"#), Vec::new()).map(drop)
}

/// Has the server running there restart with the program installed now if nothing runs in it, in one step so no work
/// begins in between (E454). Blocks.
pub fn restart_if_idle(connection: &Connection) -> Result<IdleRestart, Failed> {
    let printed = run(
        connection,
        &with_server(r#""$_ide_server" restart-if-idle"#),
        Vec::new(),
    )?;
    idle_restart_of(&printed)
}

/// What `restart-if-idle` printed.
pub(crate) fn idle_restart_of(printed: &str) -> Result<IdleRestart, Failed> {
    serde_json::from_str(printed.trim()).map_err(|error| Failed::Other(format!("restart: {error}: {printed}")))
}

/// Runs `script` there with `input` on its standard input and gives what it printed.
fn run(connection: &Connection, script: &str, input: Vec<u8>) -> Result<String, Failed> {
    let ended = connection.run(script, "ide-server install", input, UPLOAD);
    let (finished, cut_short) = ended.map_err(|failure| Failed::Other(failure.to_string()))?;
    printed(finished, cut_short)
}

/// What a script printed that ended as `finished`, having left some of its input where it was `cut_short`.
fn printed(finished: Finished, cut_short: Option<io::Error>) -> Result<String, Failed> {
    match (finished.ending, cut_short) {
        (Ending::Code(0), None) => Ok(String::from_utf8_lossy(&finished.stdout).into_owned()),
        (Ending::Code(0), Some(error)) => Err(Failed::Other(error.to_string())),
        (Ending::Code(CANNOT_RUN), _) => Err(Failed::CannotRun),
        (ending, _) => Err(Failed::Other(match finished.stderr.text.trim() {
            "" => format!("{ending:?}"),
            said => said.to_string(),
        })),
    }
}

#[cfg(test)]
mod tests;
