//! Putting the Dango server on a Linux host and taking it off again (E119, R30): the app carries a static `ide-server`
//! per processor, uploads the one the host's `uname -sm` names over the master connection with `cat >`, into the
//! state folder under the neutral id and the version with a link in `~/.local/bin`, and lets it set up its own start
//! (E296). Nothing is downloaded on the host. A newer program takes effect once the running server restarts, which
//! `restart` does with the program installed now.

use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use ide_process::{Ending, Kind, Supervisor};

use crate::Connection;
use crate::script::{FIND_SERVER, quote, with_server};

/// How long an upload with the server's setup may take; the program is some megabytes over a slow link.
const UPLOAD: Duration = Duration::from_secs(300);
/// The exit code of a shell that may not run a program, as in a folder mounted `noexec`.
const CANNOT_RUN: i32 = 126;

/// What the host is, as the probe found it: its processor where the app carries a server for it, and its server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The app's name of the processor (`x86_64`, `aarch64`) on a Linux host it carries a server for.
    pub arch: Option<&'static str>,
    pub server: Option<Server>,
}

/// The Dango server a host has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// Its version; empty for one too old to say.
    pub version: String,
    /// Whether it is the one the app installed, which it may replace.
    pub ours: bool,
}

impl Found {
    /// The probe's script lines for the server and the system.
    pub(crate) const PROBE: &str = concat!(
        r#"printf 'SYSTEM=%s\n' "$(uname -sm 2>/dev/null)";"#,
        r#"_ide_server=$(command -v ide-server 2>/dev/null)||{ _ide_server="$HOME/.local/bin/ide-server";[ -x "$_ide_server" ]||_ide_server=;};"#,
        r#"[ -n "$_ide_server" ]&&printf 'SERVER=%s\t%s\n' "$_ide_server" "$("$_ide_server" version 2>/dev/null)";"#,
    );

    /// Reads one line of the probe's output; whether it was one of these.
    pub(crate) fn read_line(&mut self, line: &str) -> bool {
        if let Some(system) = line.strip_prefix("SYSTEM=") {
            self.arch = arch_of(system);
        } else if let Some(server) = line.strip_prefix("SERVER=") {
            let (path, version) = server.split_once('\t').unwrap_or((server, ""));
            self.server = Some(Server {
                version: version.trim().to_string(),
                ours: path.ends_with("/.local/bin/ide-server"),
            });
        } else {
            return false;
        }
        true
    }

    /// Whether the app should offer to install its server: the host has none, and the app carries one for it.
    pub fn wants_install(&self) -> bool {
        self.arch.is_some() && self.server.is_none()
    }

    /// Whether the app should replace the server it installed with its own of `version`: only a later one, so two
    /// Macs of different versions do not swap it back and forth.
    pub fn wants_update(&self, version: &str) -> bool {
        self.arch.is_some()
            && self
                .server
                .as_ref()
                .is_some_and(|server| server.ours && later(version, &server.version))
    }
}

/// Whether version `a` is later than `b` by their dotted numbers; a version too old to be told counts as the earliest.
fn later(a: &str, b: &str) -> bool {
    let numbers = |version: &str| -> Vec<u64> {
        version
            .split('.')
            .map(|part| part.trim().parse().unwrap_or(0))
            .collect()
    };
    numbers(a) > numbers(b)
}

/// The Dango server running on the host, as its status tells.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Running {
    pub version: String,
    /// The work a restart would end; `None` from a server too old to say.
    #[serde(default)]
    pub running: Option<Vec<String>>,
}

impl Running {
    /// Whether nothing runs in it that a restart would end.
    pub fn idle(&self) -> bool {
        self.running.as_ref().is_some_and(Vec::is_empty)
    }
}

/// The processor in `uname -sm`'s answer, on a Linux host the app carries a server for.
fn arch_of(system: &str) -> Option<&'static str> {
    let mut words = system.split_whitespace();
    if words.next()? != "Linux" {
        return None;
    }
    match words.next()? {
        "x86_64" | "amd64" => Some("x86_64"),
        "aarch64" | "arm64" => Some("aarch64"),
        _ => None,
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

/// Why an upload failed.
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

/// Uploads `program`, the app's server for the host's processor, as version `version` under the neutral `id`, and
/// sets up its start; blocks for up to some minutes, so run it off the main thread.
pub fn install(connection: &Connection, program: &Path, id: &str, version: &str) -> Result<Setup, Failed> {
    let bytes = std::fs::read(program).map_err(|error| Failed::Other(format!("{}: {error}", program.display())))?;
    let printed = run(connection, &install_script(id, version), &bytes)?;
    serde_json::from_str(printed.trim()).map_err(|error| Failed::Other(format!("setup: {error}: {printed}")))
}

/// Stops and removes the server the app installed under `id`, with its data there.
pub fn uninstall(connection: &Connection, id: &str) -> Result<(), Failed> {
    run(connection, &uninstall_script(id), &[]).map(drop)
}

/// The server running there, `None` where none answers; blocks, so run it off the main thread.
pub fn running(connection: &Connection) -> Result<Option<Running>, Failed> {
    let printed = run(connection, &with_server(r#""$_ide_server" status 2>/dev/null||:"#), &[])?;
    Ok(running_of(&printed))
}

/// The server `status` printed, if it printed one.
fn running_of(printed: &str) -> Option<Running> {
    serde_json::from_str(printed.trim()).ok()
}

/// Ends the server running there and starts the program installed now, ending what runs in it; blocks.
pub fn restart(connection: &Connection) -> Result<(), Failed> {
    run(connection, &with_server(r#""$_ide_server" restart"#), &[]).map(drop)
}

/// Runs `script` there with `input` on its standard input and gives what it printed.
fn run(connection: &Connection, script: &str, input: &[u8]) -> Result<String, Failed> {
    let mut command = connection.command(script);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let supervisor = Supervisor::global();
    let mut spawned = supervisor
        .spawn_awaited(command, Kind::Tool, "ide-server install")
        .map_err(|error| Failed::Other(error.to_string()))?;
    let written = spawned.stdin.take().map(|mut stdin| stdin.write_all(input));
    let mut printed = String::new();
    if let Some(mut stdout) = spawned.stdout.take() {
        let _ = stdout.read_to_string(&mut printed);
    }
    let mut said = String::new();
    if let Some(mut stderr) = spawned.stderr.take() {
        let _ = stderr.read_to_string(&mut said);
    }
    let ending = supervisor.wait(spawned.id, UPLOAD);
    if ending.is_none() {
        supervisor.stop(spawned.id, Duration::from_secs(1));
        supervisor.release(spawned.id);
    }
    match ending {
        Some(Ending::Code(0)) => Ok(printed),
        Some(Ending::Code(CANNOT_RUN)) => Err(Failed::CannotRun),
        Some(ending) => Err(Failed::Other(match said.trim() {
            "" => format!("{ending:?}"),
            said => said.to_string(),
        })),
        None if matches!(written, Some(Err(_))) => Err(Failed::Other("the connection ended".into())),
        None => Err(Failed::Other("took too long".into())),
    }
}

#[cfg(test)]
mod tests;
