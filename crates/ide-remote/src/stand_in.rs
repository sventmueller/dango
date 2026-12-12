//! Agents of a remote workspace (E25): a folder of stand-ins, one small script per agent program installed there,
//! comes first in the `PATH` the workspace's agents get. The agent crates find, check and start a stand-in as they
//! would the program; the stand-in starts the app's executable in a mode that runs the program there over ssh, its
//! pipes passed through unchanged.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::script::{agent_script, quote, through_any_shell};
use crate::{SSH, Target, session};

/// The first argument of the app's executable in the stand-in mode.
pub const MODE: &str = "--remote-stand-in";
/// The first argument of the app's executable in the mode that runs a terminal's shell there.
pub const TERMINAL_MODE: &str = "--remote-terminal";
/// The file beside the stand-ins that says how they reach the other machine.
pub(crate) const FORWARD: &str = ".forward.json";

/// Where and how a stand-in reaches the other machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forward {
    /// The machine and folder.
    pub target: Target,
    /// The master connection's socket.
    pub control: PathBuf,
    /// Options before all others.
    #[serde(default)]
    pub options: Vec<String>,
    /// The workspace's folder on this Mac, below which a stand-in started in a subfolder works in the one there.
    #[serde(default)]
    pub base: Option<PathBuf>,
}

impl Forward {
    /// Writes it into `bin`, where stand-ins and terminals read it.
    pub fn save(&self, bin: &Path) -> io::Result<()> {
        std::fs::create_dir_all(bin)?;
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        let new = bin.join(format!("{FORWARD}.new"));
        std::fs::write(&new, bytes)?;
        std::fs::rename(new, bin.join(FORWARD))
    }

    /// The forward written into `bin`, the stand-ins' folder of a remote workspace whose connection was opened.
    pub fn of(bin: &Path) -> Option<Forward> {
        Forward::read(&bin.join(FORWARD).to_string_lossy()).ok()
    }

    fn read(spec: &str) -> Result<Forward, String> {
        let bytes = std::fs::read(spec).map_err(|e| e.to_string())?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
    }

    /// The folder there for a program started in `cwd` on this Mac.
    fn folder(&self, cwd: &Path) -> String {
        let base = self.base.as_deref().and_then(|base| base.canonicalize().ok());
        let rest = match (&base, cwd.canonicalize()) {
            (Some(base), Ok(cwd)) => cwd.strip_prefix(base).map(Path::to_path_buf).unwrap_or_default(),
            _ => PathBuf::new(),
        };
        if rest.as_os_str().is_empty() {
            return self.target.folder.clone();
        }
        let folder = match self.target.folder.as_str() {
            "" => "~",
            "/" => "",
            folder => folder.trim_end_matches('/'),
        };
        format!("{folder}/{}", rest.display())
    }

    /// ssh running `script` in `/bin/sh` there through the master connection, without a terminal; it never asks a
    /// question, so a closed connection fails at once instead of waiting for an answer nobody gives.
    pub fn command(&self, script: &str) -> Command {
        let mut command = Command::new(SSH);
        command
            .args(&self.options)
            .args(["-T", "-o", "BatchMode=yes"])
            .args(session::shared(&self.control))
            .args(self.target.port_args())
            .args(["--", &self.target.destination(), &through_any_shell(script)])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// ssh whose standard input and output are a connection to the Unix socket `socket` there, through the master
    /// connection (`-W`), so that a debug adapter that only listens is reached without a port on either machine (E216).
    pub fn stdio_to(&self, socket: &str) -> Command {
        let mut command = Command::new(SSH);
        command
            .args(&self.options)
            .args(["-T", "-o", "BatchMode=yes"])
            .args(session::shared(&self.control))
            .args(self.target.port_args())
            .args(["-W", socket, "--", &self.target.destination()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// ssh asking the master to forward the port `local` of this Mac's loopback to the port `there` of the loopback
    /// there (E216), or with `cancel` to stop that; only 127.0.0.1 listens, so no other machine reaches it.
    pub fn port(&self, local: u16, there: u16, cancel: bool) -> Command {
        let mut command = Command::new(SSH);
        command
            .args(&self.options)
            .args(["-o", "BatchMode=yes", "-o", "ClearAllForwardings=no"])
            .args(session::shared(&self.control))
            .args(["-O", if cancel { "cancel" } else { "forward" }])
            .args(["-L", &format!("127.0.0.1:{local}:127.0.0.1:{there}")])
            .args(self.target.port_args())
            .args(["--", &self.target.destination()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        command
    }
}

/// Whether a variable of the agent's environment may travel to the other machine: the agents' own settings, never
/// what looks like a secret (R24), as the command line there is visible to every user in `ps`.
pub fn travels(name: &str) -> bool {
    const OWN: [&str; 4] = ["CLAUDE_CODE_", "CLAUDE_AGENT_", "CODEX_", "MCP_"];
    const SECRET: [&str; 5] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "AUTH"];
    let upper = name.to_ascii_uppercase();
    OWN.iter().any(|own| upper.starts_with(own)) && !SECRET.iter().any(|secret| upper.contains(secret))
}

/// Writes a stand-in for each of `programs` into `bin`, which starts `app` in the stand-in mode, and the forward they
/// read beside them, which stays in place for the terminals that start meanwhile; earlier stand-ins go.
pub fn write(bin: &Path, app: &Path, forward: &Forward, programs: &[String]) -> io::Result<()> {
    if let Ok(entries) = std::fs::read_dir(bin) {
        for entry in entries.flatten().filter(|entry| entry.file_name() != FORWARD) {
            std::fs::remove_file(entry.path())?;
        }
    }
    forward.save(bin)?;
    let spec = bin.join(FORWARD);
    for program in programs {
        if program.is_empty() || program.contains('/') || program.starts_with('.') {
            continue;
        }
        let path = bin.join(program);
        let script = format!(
            "#!/bin/sh\nexec {} {MODE} {} {} \"$@\"\n",
            quote(&app.to_string_lossy()),
            quote(&spec.to_string_lossy()),
            quote(program)
        );
        std::fs::write(&path, script)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// The stand-in mode: `args` after `MODE` are the forward's file, the program and its arguments. Runs the program
/// there over ssh, in the folder there this process works in, with the variables of this process that travel, and
/// returns its exit status.
pub fn run(args: &[String]) -> i32 {
    let [spec, program, rest @ ..] = args else {
        eprintln!("stand-in: a stand-in needs its forward and program");
        return 2;
    };
    let forward = match Forward::read(spec) {
        Ok(forward) => forward,
        Err(error) => {
            eprintln!("stand-in: {spec}: {error}");
            return 2;
        }
    };
    let env: Vec<(String, String)> = std::env::vars().filter(|(name, _)| travels(name)).collect();
    let folder = std::env::current_dir().map_or_else(|_| forward.target.folder.clone(), |cwd| forward.folder(&cwd));
    let script = agent_script(&folder, program, rest, &env);
    session::run(&forward, false, &through_any_shell(&script))
}

/// The terminal mode: `args` after `TERMINAL_MODE` are the forward's file and the command there. Runs it in this
/// process's terminal and returns its exit status.
pub fn run_terminal(args: &[String]) -> i32 {
    let [spec, command] = args else {
        eprintln!("terminal: a remote terminal needs its forward and command");
        return 2;
    };
    match Forward::read(spec) {
        Ok(forward) => session::run(&forward, true, command),
        Err(error) => {
            eprintln!("terminal: {spec}: {error}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_agents_own_settings_travel() {
        assert!(travels("CLAUDE_CODE_ENTRYPOINT"));
        assert!(travels("CODEX_HOME"));
        assert!(!travels("CLAUDE_CODE_OAUTH_TOKEN"));
        assert!(!travels("ANTHROPIC_API_KEY"));
        assert!(!travels("PATH"));
        assert!(!travels("MCP_SECRET_X"));
    }

    #[test]
    fn a_port_is_forwarded_on_the_loopback_of_both_machines_only() {
        let forward = Forward {
            target: Target {
                host: "box".into(),
                port: Some(2222),
                ..Target::default()
            },
            control: PathBuf::from("/tmp/c"),
            options: Vec::new(),
            base: None,
        };
        let args = |cancel| -> Vec<String> {
            forward
                .port(40123, 3000, cancel)
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        };
        let on = args(false);
        let at = |args: &[String], flag: &str| args.iter().position(|arg| arg == flag).map(|i| args[i + 1].clone());
        assert_eq!(at(&on, "-O").as_deref(), Some("forward"));
        assert_eq!(at(&on, "-L").as_deref(), Some("127.0.0.1:40123:127.0.0.1:3000"));
        assert_eq!(at(&on, "-S").as_deref(), Some("/tmp/c"));
        assert_eq!(at(&on, "-p").as_deref(), Some("2222"));
        assert_eq!(on.last().map(String::as_str), Some("box"));
        assert_eq!(at(&args(true), "-O").as_deref(), Some("cancel"));
    }

    #[test]
    fn a_socket_there_is_reached_through_the_master_without_a_port() {
        let forward = Forward {
            target: Target {
                host: "box".into(),
                ..Target::default()
            },
            control: PathBuf::from("/tmp/c"),
            options: Vec::new(),
            base: None,
        };
        let args: Vec<String> = forward
            .stdio_to("/tmp/dap.x/s")
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let at = |flag: &str| args.iter().position(|arg| arg == flag).map(|i| args[i + 1].clone());
        assert_eq!(at("-W").as_deref(), Some("/tmp/dap.x/s"));
        assert_eq!(at("-S").as_deref(), Some("/tmp/c"));
        assert!(args.contains(&"ControlMaster=no".to_string()), "{args:?}");
        assert_eq!(args.last().map(String::as_str), Some("box"));
    }

    #[test]
    fn a_stand_in_starts_the_app_in_its_mode_with_the_programs_arguments() {
        let dir = ide_core::testing::scratch("remote-stand-in");
        let app = dir.join("fake app");
        std::fs::write(&app, "#!/bin/sh\nprintf '%s|' \"$@\"\n").unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        let bin = dir.join("bin");
        let forward = Forward {
            target: Target {
                host: "box".into(),
                ..Target::default()
            },
            control: dir.join("c"),
            options: Vec::new(),
            base: None,
        };
        write(&bin, &app, &forward, &["claude".into(), "../evil".into()]).unwrap();
        assert!(!bin.join("../evil").exists());
        let output = Command::new(bin.join("claude"))
            .args(["--print", "a b"])
            .output()
            .unwrap();
        let shown = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            shown,
            format!("{MODE}|{}|claude|--print|a b|", bin.join(".forward.json").display())
        );
        let read: Forward = serde_json::from_slice(&std::fs::read(bin.join(".forward.json")).unwrap()).unwrap();
        assert_eq!(read, forward);
    }

    #[test]
    fn a_program_started_in_a_subfolder_works_in_the_one_there() {
        let base = ide_core::testing::scratch("remote-folder");
        std::fs::create_dir_all(base.join("a b/c")).unwrap();
        let forward = |folder: &str| Forward {
            target: Target {
                folder: folder.into(),
                ..Target::default()
            },
            control: "/nonexistent/c".into(),
            options: Vec::new(),
            base: Some(base.to_path_buf()),
        };
        assert_eq!(forward("/srv/app/").folder(&base.join("a b/c")), "/srv/app/a b/c");
        assert_eq!(forward("").folder(&base.join("a b")), "~/a b");
        assert_eq!(forward("/").folder(&base.join("a b")), "/a b");
        assert_eq!(forward("~/app").folder(&base), "~/app");
        assert_eq!(forward("/srv/app").folder(Path::new("/tmp")), "/srv/app");
    }
}
