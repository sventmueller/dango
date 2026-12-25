//! Which process a file in the store belongs to, and whether it still runs.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use ide_core::atomic_write;
use ide_core::system;
use serde::{Deserialize, Serialize};

use crate::id::Key;

/// A process by its number and its start: the system hands a number out again, but not with the same start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Process {
    pub(super) pid: u32,
    /// As `system::start_time` tells it; 0 where the system does not.
    pub(super) started: u64,
}

/// What a running process says of itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Running {
    /// The id of its app.
    pub(super) app: String,
    pub(super) process: Process,
    pub(super) held: Vec<Key>,
}

impl Process {
    pub(super) fn own() -> Process {
        let pid = std::process::id();
        Process {
            pid,
            started: system::start_time(pid).unwrap_or(0),
        }
    }

    /// Whether it still runs. One that is there but whose start is unknown counts as running, so nothing of it is lost.
    pub(super) fn is_alive(self) -> bool {
        match system::start_time(self.pid) {
            Some(started) => self.started == 0 || started == self.started,
            None => system::exists(self.pid),
        }
    }

    /// How the names of its files and folders begin.
    pub(super) fn name(self) -> String {
        format!("{}-{}", self.pid, self.started)
    }

    /// The process a file or folder called `name` belongs to.
    pub(super) fn named(name: &str) -> Option<Process> {
        // `atomic_write` puts a dot before the name of the file it has not finished.
        let mut parts = name.trim_start_matches('.').split('-');
        let (pid, started) = (parts.next()?, parts.next()?);
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        if !digits(pid) || !digits(started) {
            return None;
        }
        Some(Process {
            pid: pid.parse().ok()?,
            started: started.parse().ok()?,
        })
    }

    /// A file in `folder` for one more store this process opens.
    pub(super) fn file_in(self, folder: &Path) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        folder.join(format!("{}-{n}.json", self.name()))
    }
}

impl Running {
    /// What `file` says; none if its process took it away meanwhile.
    pub(super) fn read(file: &Path) -> io::Result<Option<Running>> {
        atomic_write::read_json(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_its_process_and_a_number_given_out_again_is_another_one() {
        let own = Process::own();
        assert!(own.is_alive());
        assert_eq!(Process::named(&format!("{}-0123abc", own.name())), Some(own));
        assert_eq!(Process::named(&format!(".{}-0.json.7-1.tmp", own.name())), Some(own));
        assert_eq!(Process::named("notes.txt"), None);
        assert_eq!(Process::named("12"), None);
        let earlier = Process {
            started: own.started - 1,
            ..own
        };
        assert!(!earlier.is_alive());
    }
}
