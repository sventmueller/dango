//! The server under `systemd --user` on Linux (E296): `setup` writes and enables a user unit where the user has a
//! systemd instance, a start then goes through it, and the server asks systemd to start it again on a restart; on a
//! host without one the server starts detached as before. Whether systemd keeps the user's services after logout
//! (linger) is reported, since without it the server ends with the last session.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::cli_error::CliError;

/// The unit's name, neutral like the program's.
const UNIT: &str = "ide-server.service";
/// The exit code that asks systemd for a restart: `Restart=on-failure` restarts on any code but 0.
pub(crate) const RESTART_CODE: u8 = 75;
/// Where the app installs the program, so the unit runs whichever version that link names.
const INSTALLED: &str = ".local/bin/ide-server";

/// What `setup` found on the host, as the app reads it.
#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Setup {
    pub(crate) systemd: bool,
    /// Whether the user's services outlive the last logout; `None` when unknown.
    pub(crate) linger: Option<bool>,
}

/// `setup`: enables the unit where the user has systemd and prints what it found as JSON.
pub(crate) fn setup() -> Result<(), CliError> {
    let found = setup_in(&System::here())?;
    println!("{}", serde_json::to_string(&found)?);
    Ok(())
}

/// `uninstall`: stops and removes the unit, if there is one.
pub(crate) fn uninstall() -> Result<(), CliError> {
    uninstall_in(&System::here())
}

/// Starts the server through its unit where it has one, else detached.
pub(crate) fn start() -> Result<(), CliError> {
    let system = System::here();
    if system.unit().exists() && system.systemctl(&["start", UNIT]) {
        return Ok(());
    }
    start_detached()
}

/// Starts `serve` in a session of its own, so it outlives the terminal and the ssh connection that started it.
pub(crate) fn start_detached() -> Result<(), CliError> {
    let program = std::env::current_exe()?;
    Ok(detached(program).spawn().map(drop)?)
}

/// `program serve` in a process group of its own, without the terminal's input and output.
pub(crate) fn detached(program: PathBuf) -> Command {
    use std::os::unix::process::CommandExt as _;
    let mut command = Command::new(program);
    command
        .arg("serve")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    command
}

/// Whether systemd runs this process as a service, which then restarts it.
pub(crate) fn managed() -> bool {
    ide_server::runs_under_systemd()
}

/// The host as `setup` sees it: the home and configuration folders and the programs it asks.
struct System {
    home: PathBuf,
    config: PathBuf,
    program: PathBuf,
    systemctl: String,
    loginctl: String,
}

impl System {
    fn here() -> Self {
        let home = ide_core::paths::home();
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        Self {
            program: std::env::current_exe().unwrap_or_else(|_| home.join(INSTALLED)),
            home,
            config,
            systemctl: "systemctl".into(),
            loginctl: "loginctl".into(),
        }
    }

    fn unit(&self) -> PathBuf {
        self.config.join("systemd/user").join(UNIT)
    }

    /// Whether `systemctl --user` with `args` succeeded.
    fn systemctl(&self, args: &[&str]) -> bool {
        quiet(Command::new(&self.systemctl).arg("--user").args(args))
            .status()
            .inspect_err(|why| not_run(&self.systemctl, why))
            .is_ok_and(|status| status.success())
    }

    fn linger(&self) -> Option<bool> {
        let user = std::env::var("USER").ok()?;
        let output = quiet(Command::new(&self.loginctl).args(["show-user", &user, "--property=Linger", "--value"]))
            .stdout(Stdio::piped())
            .output()
            .inspect_err(|why| not_run(&self.loginctl, why))
            .ok()?;
        output
            .status
            .success()
            .then(|| linger_of(&String::from_utf8_lossy(&output.stdout)))
            .flatten()
    }
}

/// Reports that `program` did not run, unless the host has none, as one without systemd.
fn not_run(program: &str, why: &std::io::Error) {
    if why.kind() != std::io::ErrorKind::NotFound {
        ide_core::diag::report("running a program of systemd", format!("{program}: {why}"));
    }
}

fn setup_in(system: &System) -> Result<Setup, CliError> {
    if !system.systemctl(&["show-environment"]) {
        return Ok(Setup {
            systemd: false,
            linger: None,
        });
    }
    let unit = system.unit();
    let text = unit_text(&exec_of(&system.program, &system.home));
    ide_core::atomic_write::write_installed(&unit, text.as_bytes())
        .map_err(|error| CliError::File(unit.clone(), error))?;
    if !system.systemctl(&["daemon-reload"]) || !system.systemctl(&["enable", UNIT]) {
        return Err(CliError::NotEnabled);
    }
    Ok(Setup {
        systemd: true,
        linger: system.linger(),
    })
}

fn uninstall_in(system: &System) -> Result<(), CliError> {
    let unit = system.unit();
    if !unit.exists() {
        return Ok(());
    }
    system.systemctl(&["disable", "--now", UNIT]);
    std::fs::remove_file(&unit).map_err(|error| CliError::File(unit.clone(), error))?;
    system.systemctl(&["daemon-reload"]);
    Ok(())
}

/// The program the unit starts: the installed link while this program is the one it names, so an update needs no new
/// unit, else this program.
fn exec_of(program: &Path, home: &Path) -> String {
    let link = home.join(INSTALLED);
    let same = match (std::fs::canonicalize(&link), std::fs::canonicalize(program)) {
        (Ok(linked), Ok(own)) => linked == own,
        _ => false,
    };
    if same {
        format!("%h/{INSTALLED}")
    } else {
        program.to_string_lossy().into_owned()
    }
}

fn unit_text(exec: &str) -> String {
    let exec = if exec.contains([' ', '"', '\\']) {
        format!("\"{}\"", exec.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        exec.to_string()
    };
    format!(
        "[Unit]\nDescription=ide-server\n\n[Service]\nExecStart={exec} serve\nRestart=on-failure\nRestartSec=1\n\n\
         [Install]\nWantedBy=default.target\n"
    )
}

/// What `loginctl --property=Linger --value` printed.
fn linger_of(printed: &str) -> Option<bool> {
    match printed.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

fn quiet(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

#[cfg(test)]
mod tests;
