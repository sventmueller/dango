//! The copy's way to a server over the workspace's master connection (E208): the shells are sessions on it, and who the
//! server is comes from `ssh -G`, which resolves the user's configuration without connecting (E209).

use std::io::{self, Read};
use std::process::{Command, Stdio};
use std::time::Duration;

use ide_process::{Kind, Supervisor};
use ide_remote::Forward;

use crate::Transport;

/// The copy's transport through the connection `forward` describes.
pub struct Ssh {
    forward: Forward,
    agent: Option<Box<dyn Fn() -> Command + Send + Sync>>,
}

impl Ssh {
    /// The transport through `forward`.
    pub fn new(forward: Forward) -> Ssh {
        Ssh { forward, agent: None }
    }

    /// The transport through `forward` whose `agent` makes the shell that forwards this Mac's ssh agent.
    pub fn with_agent(forward: Forward, agent: impl Fn() -> Command + Send + Sync + 'static) -> Ssh {
        Ssh {
            forward,
            agent: Some(Box::new(agent)),
        }
    }
}

impl Transport for Ssh {
    fn shell(&self) -> Command {
        self.forward.command("exec /bin/sh")
    }

    fn host(&self, limit: Duration) -> io::Result<String> {
        let target = &self.forward.target;
        let mut command = Command::new(ide_remote::SSH);
        command.args(&self.forward.options).arg("-G");
        if let Some(port) = target.port {
            command.args(["-p", &port.to_string()]);
        }
        command
            .args(["--", &target.destination()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let supervisor = Supervisor::global();
        let spawned = supervisor.spawn_awaited(command, Kind::Tool, "ssh -G")?;
        let ended = supervisor.wait(spawned.id, limit);
        if ended.is_none() {
            supervisor.release(spawned.id);
            supervisor.stop(spawned.id, Duration::ZERO);
            return Err(io::Error::new(io::ErrorKind::TimedOut, "ssh -G took too long"));
        }
        let mut text = String::new();
        if let Some(mut stdout) = spawned.stdout {
            stdout.read_to_string(&mut text)?;
        }
        resolved(&text).ok_or_else(|| io::Error::other("ssh -G named no host"))
    }

    fn label(&self) -> String {
        format!("ssh {} (copy)", self.forward.target.account())
    }

    fn agent_shell(&self) -> Option<Command> {
        self.agent.as_ref().map(|agent| agent())
    }

    fn forward_port(&self, local: u16, there: u16, cancel: bool) -> io::Result<()> {
        let supervisor = Supervisor::global();
        let label = format!("ssh -O forward {there}");
        let spawned = supervisor.spawn_awaited(self.forward.port(local, there, cancel), Kind::Tool, label)?;
        let Some(ended) = supervisor.wait(spawned.id, FORWARD_LIMIT) else {
            supervisor.release(spawned.id);
            supervisor.stop(spawned.id, Duration::ZERO);
            return Err(io::Error::new(io::ErrorKind::TimedOut, "ssh -O forward took too long"));
        };
        if matches!(ended, ide_process::Ending::Code(0)) {
            return Ok(());
        }
        let mut said = String::new();
        if let Some(mut stderr) = spawned.stderr {
            let _ = stderr.read_to_string(&mut said);
        }
        Err(io::Error::other(if said.trim().is_empty() {
            format!("ssh -O forward ended with {ended:?}")
        } else {
            said.trim().to_string()
        }))
    }
}

/// How long the master may take to set up or drop a forward.
const FORWARD_LIMIT: Duration = Duration::from_secs(10);

/// `user@hostname:port` from what `ssh -G` printed.
fn resolved(text: &str) -> Option<String> {
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(' ').map(str::trim))
            .filter(|value| !value.is_empty())
    };
    let host = value("hostname")?;
    let port = value("port").unwrap_or("22");
    Some(match value("user") {
        Some(user) => format!("{user}@{host}:{port}"),
        None => format!("{host}:{port}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_what_the_configuration_resolves() {
        let text = "user sven\nhostname 10.0.0.5\nport 2222\nhostkeyalias x\n";
        assert_eq!(resolved(text).as_deref(), Some("sven@10.0.0.5:2222"));
        assert_eq!(resolved("hostname box\n").as_deref(), Some("box:22"));
        assert_eq!(resolved("user x\n"), None);
    }

    #[test]
    fn ssh_g_resolves_without_connecting() {
        let dir = ide_core::testing::scratch("copy-ssh-g");
        let config = dir.join("config");
        std::fs::write(
            &config,
            "Host alias\n  HostName 192.0.2.7\n  User someone\n  Port 2200\n",
        )
        .unwrap();
        let transport = Ssh::new(Forward {
            target: ide_remote::Target {
                host: "alias".into(),
                ..ide_remote::Target::default()
            },
            control: dir.join("c"),
            options: vec!["-F".into(), config.to_string_lossy().into_owned()],
            base: None,
        });
        assert_eq!(
            transport.host(Duration::from_secs(10)).unwrap(),
            "someone@192.0.2.7:2200"
        );
    }
}
