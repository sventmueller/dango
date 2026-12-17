//! How `server-state.json` is read at a start and kept with its backup (docs/phase-30.md, stage 5): a missing, damaged
//! or unreadable file never turns into an empty state written over it, a state that had to start anew or from the
//! backup gets a new epoch clients notice, and session numbers never repeat over restarts.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::Kept;
use super::owned::{VERSION, migrate, new_id};

/// What a start read of the state.
pub(super) struct Loaded {
    pub(super) kept: Kept,
    /// Whether the state may be written to the file; not where the file exists but could not be read, which a later
    /// start may still read.
    pub(super) writable: bool,
}

/// The file the last good state is copied to after each save.
pub(super) fn backup_of(file: &Path) -> PathBuf {
    file.with_extension("json.bak")
}

/// The lowest number the server may give an agent session in this run: past every number of an earlier run, even
/// one whose state was lost, as numbers count up from the time of the start.
pub(super) fn session_floor() -> u64 {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX >> 16));
    ide_wire::SERVER_SESSIONS.saturating_add(millis)
}

/// Reads the server's file: a damaged one is put aside and the backup taken, one that cannot be read is left alone;
/// one of an older version is migrated, keeping a copy (E388).
pub(super) fn read(file: &Path) -> Loaded {
    let (mut kept, renewed, writable) = match std::fs::read(file) {
        Ok(bytes) if ide_core::atomic_write::is_torn(&bytes) => (from_backup(file), true, true),
        Ok(bytes) => match serde_json::from_slice::<Kept>(&bytes) {
            Ok(kept) => {
                keep_older(file, &kept, &bytes);
                (kept, false, true)
            }
            Err(error) => {
                let aside = file.with_extension(format!("damaged-{}.json", now()));
                ide_core::diag::report(
                    "server",
                    format!("server-state.json was damaged ({error}), kept as {}", aside.display()),
                );
                let put_aside = std::fs::rename(file, &aside);
                if let Err(error) = &put_aside {
                    ide_core::diag::report("server", format!("the damaged state was not put aside: {error}"));
                }
                (from_backup(file), true, put_aside.is_ok())
            }
        },
        Err(error) if error.kind() == ErrorKind::NotFound => (from_backup(file), true, true),
        Err(error) => {
            ide_core::diag::report(
                "server",
                format!("server-state.json could not be read ({error}); it stays as it is and this run keeps nothing"),
            );
            (from_backup(file), true, false)
        }
    };
    if kept.version < VERSION {
        migrate(&mut kept);
    }
    if renewed || kept.epoch.is_empty() {
        kept.epoch = new_id();
    }
    kept.sessions = kept.sessions.max(session_floor());
    Loaded { kept, writable }
}

/// The state of the backup, an empty one where there is none that reads.
fn from_backup(file: &Path) -> Kept {
    match ide_core::atomic_write::read_json::<Kept>(&backup_of(file)) {
        Ok(Some(kept)) => kept,
        Ok(None) => Kept::default(),
        Err(error) => {
            ide_core::diag::report(
                "server",
                format!("the backup of the state does not read either: {error}"),
            );
            Kept::default()
        }
    }
}

/// Keeps a file of an older version as it was before it is migrated.
fn keep_older(file: &Path, kept: &Kept, bytes: &[u8]) {
    if kept.version >= VERSION {
        return;
    }
    let copy = file.with_extension(format!("v{}.json", kept.version));
    if let Err(error) = ide_core::atomic_write::write(&copy, bytes) {
        ide_core::diag::report("server", format!("the older state was not kept: {error}"));
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Writes `kept` to `file` and then to its backup, each replaced whole.
pub(super) fn write(file: &Path, kept: &Kept) -> std::io::Result<()> {
    ide_core::atomic_write::write_json(file, kept)?;
    if let Err(error) = ide_core::atomic_write::write_json(&backup_of(file), kept) {
        ide_core::diag::report("server", format!("the backup of the state was not refreshed: {error}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
