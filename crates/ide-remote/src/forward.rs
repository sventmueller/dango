//! How a program on this Mac reaches the other machine through the workspace's master connection.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::script::through_any_shell;
use crate::{SSH, Target};

/// The file beside the stand-ins that says how they reach the other machine.
pub(crate) const FORWARD: &str = ".forward.json";

/// Where and how a stand-in reaches the other machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forward {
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
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        ide_core::atomic_write::write_cache(&bin.join(FORWARD), &bytes)
    }

    /// The forward written into `bin`, the stand-ins' folder of a remote workspace whose connection was opened.
    pub fn of(bin: &Path) -> Option<Forward> {
        let file = bin.join(FORWARD);
        let bytes = ide_core::diag::unless_missing("remote workspace", &file, std::fs::read(&file))?;
        serde_json::from_slice(&bytes)
            .inspect_err(|error| ide_core::diag::report("remote workspace", format!("{}: {error}", file.display())))
            .ok()
    }

    pub(crate) fn read(spec: &str) -> Result<Forward, String> {
        let bytes = std::fs::read(spec).map_err(|e| e.to_string())?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
    }

    /// The folder there for a program started in `cwd` on this Mac.
    pub(crate) fn folder(&self, cwd: &Path) -> String {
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
            .args(shared(&self.control))
            .args(self.target.port_args())
            .args(["--", &self.target.destination(), &through_any_shell(script)])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// ssh whose standard input and output are a connection to the Unix socket `socket` there, through the master
    /// connection (`-W`), so that a debug adapter that only listens is reached without a port on either machine.
    pub fn stdio_to(&self, socket: &str) -> Command {
        let mut command = Command::new(SSH);
        command
            .args(&self.options)
            .args(["-T", "-o", "BatchMode=yes"])
            .args(shared(&self.control))
            .args(self.target.port_args())
            .args(["-W", socket, "--", &self.target.destination()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// ssh asking the master to forward the port `local` of this Mac's loopback to the port `there` of the loopback
    /// there, or with `cancel` to stop that; only 127.0.0.1 listens, so no other machine reaches it.
    pub fn port(&self, local: u16, there: u16, cancel: bool) -> Command {
        let mut command = Command::new(SSH);
        command
            .args(&self.options)
            .args(["-o", "BatchMode=yes", "-o", "ClearAllForwardings=no"])
            .args(shared(&self.control))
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

/// The options that keep a client on the master at `control`: it neither becomes a master nor opens a connection of
/// its own, and says why it was refused whatever `LogLevel` the user's configuration sets.
pub(crate) fn shared(control: &Path) -> Vec<String> {
    vec![
        "-S".into(),
        control.to_string_lossy().into_owned(),
        "-o".into(),
        "ControlMaster=no".into(),
        "-o".into(),
        "ProxyCommand=/usr/bin/false".into(),
        "-o".into(),
        "LogLevel=ERROR".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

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
