//! The read-only copy of a remote workspace's files on this Mac (E207, phase 16): it is the workspace's folder here, so
//! the file list, quick open, search and preview work on it; the truth stays on the server and nothing flows back.
//! Who the server and folder are (E209), two framed shells there (E208), the listing compared by inode, change time
//! and size, the files fetched as a tar stream unpacked by own code (E210), and the only code that writes into the
//! copy, including the mark of each file's mode there ([`copy_mark`]) that the editor reads.

mod archive;
mod channel;
mod copy;
pub mod copy_mark;
#[doc(hidden)]
#[cfg(feature = "fuzzing")]
pub mod fuzzing;
mod git_name;
mod list;
mod manifest;
mod mirror;
mod scripts;
mod select;
pub mod ssh;
#[cfg(test)]
mod testing;

use std::io;
use std::process::Command;
use std::time::Duration;

pub use copy::{prepare, remove};
pub use list::Stat;
pub use manifest::Identity;
pub use mirror::{Hold, Mirror, Platform, Report, Start, Started, Trigger, WriteError, checksum};
pub use scripts::{Flavour, Listing};
pub use select::{Budget, Left};

/// How the copy reaches the server: a shell there and who the server is.
pub trait Transport: Send + Sync {
    /// A command whose standard input and output are a `/bin/sh` there, which reads its commands from that input.
    fn shell(&self) -> Command;
    /// The server as its configuration resolves it, `user@hostname:port`, found within `limit`.
    fn host(&self, limit: Duration) -> io::Result<String>;
    /// A name for the processes it starts.
    fn label(&self) -> String;
    /// A command like `shell` on a connection that forwards this Mac's ssh agent, where the transport has one (E212).
    fn agent_shell(&self) -> Option<Command> {
        None
    }
    /// Has the port `local` of this Mac's loopback reach the port `there` of the loopback there, or with `cancel` no
    /// longer (E216); a transport without a master connection cannot.
    fn forward_port(&self, local: u16, there: u16, cancel: bool) -> io::Result<()> {
        let _ = (local, there, cancel);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this transport forwards no ports",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Plain;

    impl Transport for Plain {
        fn shell(&self) -> Command {
            Command::new("/bin/sh")
        }

        fn host(&self, _limit: Duration) -> io::Result<String> {
            Ok("me@server:22".to_string())
        }

        fn label(&self) -> String {
            "plain".to_string()
        }
    }

    #[test]
    fn a_transport_without_a_master_connection_forwards_neither_the_agent_nor_ports() {
        let transport = Plain;
        assert!(transport.agent_shell().is_none());
        for cancel in [false, true] {
            let error = transport.forward_port(8080, 3000, cancel).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Unsupported);
            assert_eq!(error.to_string(), "this transport forwards no ports");
        }
    }
}
