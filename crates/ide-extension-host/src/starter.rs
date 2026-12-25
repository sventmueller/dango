//! How the service comes to life: as the XPC service in the app bundle, or as a child process where there is none.

use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use ide_process::{Kind, ProcessId, Supervisor};

/// A service that runs, reached through its socket.
pub struct Started {
    pub stream: UnixStream,
    pub pid: u32,
    pub control: Box<dyn Control>,
}

/// What the system has to know of the service beside the socket.
pub trait Control: Send + Sync {
    /// Work comes over the socket.
    fn work(&self) {}

    /// The work is done.
    fn rest(&self) {}

    /// The service is to end.
    fn end(&self);
}

/// Starts the service.
pub trait Starter: Send + Sync {
    fn start(&self) -> io::Result<Started>;
}

/// The XPC service in the app bundle, which macOS starts in its sandbox (E548).
#[cfg(target_os = "macos")]
pub struct XpcStarter {
    /// Its bundle identifier.
    pub name: String,
}

#[cfg(target_os = "macos")]
impl Starter for XpcStarter {
    fn start(&self) -> io::Result<Started> {
        let failed = || io::Error::other(format!("macOS did not start {}", self.name));
        let connection = ide_extension_wire::xpc::Connection::to_service(&self.name).ok_or_else(failed)?;
        let (stream, theirs) = UnixStream::pair()?;
        let pid = connection.hand_over(theirs.into()).ok_or_else(failed)?;
        Ok(Started {
            stream,
            pid,
            control: Box::new(connection),
        })
    }
}

#[cfg(target_os = "macos")]
impl Control for ide_extension_wire::xpc::Connection {
    fn work(&self) {
        self.work();
    }

    fn rest(&self) {
        self.rest();
    }

    fn end(&self) {
        self.end();
    }
}

/// The service's program as a child process, for tests and a build without a bundle. It has no sandbox beyond what the
/// program was signed with, so the app itself uses [`XpcStarter`].
pub struct ProcessStarter {
    pub supervisor: Supervisor,
    pub program: PathBuf,
    /// The folder it takes for the user's, where it keeps compiled code.
    pub home: PathBuf,
}

impl Starter for ProcessStarter {
    fn start(&self) -> io::Result<Started> {
        let (stream, theirs) = UnixStream::pair()?;
        let mut command = Command::new(&self.program);
        command
            .arg("--stdin")
            .env_clear()
            .env("HOME", &self.home)
            .stdin(Stdio::from(OwnedFd::from(theirs)))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let spawned = self.supervisor.spawn(command, Kind::Tool, "extension service")?;
        Ok(Started {
            stream,
            pid: spawned.pid,
            control: Box::new(Child {
                supervisor: self.supervisor.clone(),
                id: spawned.id,
            }),
        })
    }
}

struct Child {
    supervisor: Supervisor,
    id: ProcessId,
}

impl Control for Child {
    fn end(&self) {
        self.supervisor.stop(self.id, Duration::from_millis(200));
    }
}
