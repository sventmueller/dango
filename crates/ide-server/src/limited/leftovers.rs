//! The folders of limited sessions, in which agents write down in plain text what they read (docs/phase-43.md, R270).
//! They go with their session; those a server left as it crashed go when the next one starts.

use std::io;
use std::path::Path;

use ide_process::private_dir::PrivateDir;

const HULL: &str = "hull";

/// A folder for one session of this server. Its name has to stay short, as sockets lie in it.
pub(crate) fn folder() -> io::Result<PrivateDir> {
    PrivateDir::new(&format!("{HULL}-{}", std::process::id()))
}

/// Removes the folders of servers that no longer run.
pub(crate) fn sweep() {
    let swept = folder().and_then(|own| match own.path().parent() {
        Some(parent) => sweep_in(parent),
        None => Ok(()),
    });
    if let Err(error) = swept {
        ide_core::diag::report("removing the folders of sessions that ended", error);
    }
}

fn sweep_in(parent: &Path) -> io::Result<()> {
    for path in ide_core::atomic_write::entries(parent)? {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        if server_of(name).is_some_and(|pid| !ide_core::system::exists(pid)) {
            std::fs::remove_dir_all(&path)?;
        }
    }
    Ok(())
}

/// The process whose session had the folder `name`.
fn server_of(name: &str) -> Option<u32> {
    let (pid, _) = name.strip_prefix(HULL)?.strip_prefix('-')?.split_once('-')?;
    pid.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_folders_of_servers_that_are_gone_are_removed() {
        let dir = ide_core::testing::scratch("limited-leftovers");
        let gone = dir.path().join(format!("{HULL}-{}-0123456789abcdef", i32::MAX));
        let running = dir
            .path()
            .join(format!("{HULL}-{}-0123456789abcdef", std::process::id()));
        let other = dir.path().join("hull-notes");
        for folder in [&gone, &running, &other] {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join("session.jsonl"), "private").unwrap();
        }
        sweep_in(dir.path()).unwrap();
        assert!(!gone.exists() && running.exists() && other.exists());
    }
}
