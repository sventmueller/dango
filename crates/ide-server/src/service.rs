//! The server under `systemd --user` on Linux (E296): `setup` writes and enables a user unit where the user has a
//! systemd instance, a start then goes through it, and the server asks systemd to start it again on a restart; on a
//! host without one the server starts detached as before. Whether systemd keeps the user's services after logout
//! (linger) is reported, since without it the server ends with the last session.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The unit's name, neutral like the program's (E18).
const UNIT: &str = "ide-server.service";
/// The exit code that asks systemd for a restart: `Restart=on-failure` restarts on any code but 0.
pub(crate) const RESTART_CODE: u8 = 75;
/// Where the app installs the program (E119), so the unit runs whichever version that link names.
const INSTALLED: &str = ".local/bin/ide-server";

/// What `setup` found on the host, as the app reads it.
#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Setup {
    pub(crate) systemd: bool,
    /// Whether the user's services outlive the last logout; `None` when unknown.
    pub(crate) linger: Option<bool>,
}

/// `setup`: enables the unit where the user has systemd and prints what it found as JSON.
pub(crate) fn setup() -> Result<(), String> {
    let found = setup_in(&System::here())?;
    println!("{}", serde_json::to_string(&found).map_err(|error| error.to_string())?);
    Ok(())
}

/// `uninstall`: stops and removes the unit, if there is one.
pub(crate) fn uninstall() -> Result<(), String> {
    uninstall_in(&System::here())
}

/// Starts the server through its unit where it has one, else detached.
pub(crate) fn start() -> Result<(), String> {
    let system = System::here();
    if system.unit().exists() && system.systemctl(&["start", UNIT]) {
        return Ok(());
    }
    crate::start_detached()
}

/// Whether systemd runs this process as a service, which then restarts it.
pub(crate) fn managed() -> bool {
    std::env::var_os("INVOCATION_ID").is_some()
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
            .is_ok_and(|status| status.success())
    }

    fn linger(&self) -> Option<bool> {
        let user = std::env::var("USER").ok()?;
        let output = quiet(Command::new(&self.loginctl).args(["show-user", &user, "--property=Linger", "--value"]))
            .stdout(Stdio::piped())
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| linger_of(&String::from_utf8_lossy(&output.stdout)))
            .flatten()
    }
}

fn setup_in(system: &System) -> Result<Setup, String> {
    if !system.systemctl(&["show-environment"]) {
        return Ok(Setup {
            systemd: false,
            linger: None,
        });
    }
    let unit = system.unit();
    if let Some(folder) = unit.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let text = unit_text(&exec_of(&system.program, &system.home));
    std::fs::write(&unit, text).map_err(|error| format!("{}: {error}", unit.display()))?;
    if !system.systemctl(&["daemon-reload"]) || !system.systemctl(&["enable", UNIT]) {
        return Err("systemctl --user could not enable the server".into());
    }
    Ok(Setup {
        systemd: true,
        linger: system.linger(),
    })
}

fn uninstall_in(system: &System) -> Result<(), String> {
    let unit = system.unit();
    if !unit.exists() {
        return Ok(());
    }
    system.systemctl(&["disable", "--now", UNIT]);
    std::fs::remove_file(&unit).map_err(|error| format!("{}: {error}", unit.display()))?;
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
