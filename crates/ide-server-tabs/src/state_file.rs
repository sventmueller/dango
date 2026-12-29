//! How `server-state.json` is read at a start and kept with its backup (docs/phase-30.md, stage 5): a missing, damaged
//! or unreadable file never turns into an empty state written over it, a state that had to start anew or from the
//! backup gets a new epoch clients notice, and session numbers never repeat over restarts.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::kept::{Kept, Tab, VERSION, Workspace, folder_name, new_id, resolved};

/// What a start read of the state.
pub(crate) struct Loaded {
    pub(crate) kept: Kept,
    /// Whether the state may be written to the file; not where the file exists but could not be read, which a later
    /// start may still read.
    pub(crate) writable: bool,
}

/// The file the last good state is copied to after each save.
pub(crate) fn backup_of(file: &Path) -> PathBuf {
    file.with_extension("json.bak")
}

/// The lowest number the server may give an agent session in this run: past every number of an earlier run, even
/// one whose state was lost, as numbers count up from the time of the start.
pub(crate) fn session_floor() -> u64 {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX >> 16));
    ide_wire::SERVER_SESSIONS.saturating_add(millis)
}

/// Reads the server's file: a damaged one is put aside and the backup taken, one that cannot be read is left alone;
/// one of an older version is migrated, keeping a copy.
pub(crate) fn read(file: &Path) -> Loaded {
    let (mut kept, renewed, writable) = match std::fs::read(file) {
        Ok(bytes) if ide_core::atomic_write::is_torn(&bytes) => (from_backup(file), true, true),
        Ok(bytes) => match parse(&bytes) {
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

/// The state in `bytes`; a workspace or tab this version cannot read is set aside alone and tried again at every start,
/// so the rest stays usable and a version that knows it finds it.
fn parse(bytes: &[u8]) -> serde_json::Result<Kept> {
    let mut state: Value = serde_json::from_slice(bytes)?;
    set_aside(&mut state, "workspaces", |workspace| {
        set_aside(workspace, "tabs", |tab| Tab::deserialize(&*tab).is_ok());
        Workspace::deserialize(&*workspace).is_ok()
    });
    serde_json::from_value(state)
}

/// Moves the entries of `owner`'s list `list` that `reads` refuses to its `unread`, after trying those there again.
fn set_aside(owner: &mut Value, list: &str, mut reads: impl FnMut(&mut Value) -> bool) {
    let Some(owner) = owner.as_object_mut() else { return };
    let earlier = match owner.remove("unread") {
        Some(Value::Array(earlier)) => earlier,
        _ => Vec::new(),
    };
    let Some(Value::Array(entries)) = owner.get_mut(list) else {
        return;
    };
    entries.extend(earlier);
    let (mut read, mut unread) = (Vec::new(), Vec::new());
    for mut entry in std::mem::take(entries) {
        if reads(&mut entry) {
            read.push(entry);
        } else {
            unread.push(entry);
        }
    }
    *entries = read;
    if !unread.is_empty() {
        owner.insert("unread".to_owned(), Value::Array(unread));
    }
}

/// The state of the backup, an empty one where there is none that reads.
fn from_backup(file: &Path) -> Kept {
    let read = match std::fs::read(backup_of(file)) {
        Ok(bytes) => parse(&bytes).map_err(std::io::Error::from),
        Err(error) if error.kind() == ErrorKind::NotFound => return Kept::default(),
        Err(error) => Err(error),
    };
    match read {
        Ok(kept) => kept,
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

/// Brings a file of an older version up to [`VERSION`].
pub(crate) fn migrate(kept: &mut Kept) {
    if kept.version < 2 {
        give_ids(kept);
    }
    keep_pending_tabs(kept);
    kept.version = VERSION;
    kept.revision += 1;
}

/// Makes the tabs an older server opened for the iPhone its own; one whose agent never named its session cannot be
/// resumed and goes.
fn keep_pending_tabs(kept: &mut Kept) {
    for workspace in &mut kept.workspaces {
        workspace
            .tabs
            .retain(|tab| tab.kept() || !(tab.pending && tab.backing == ide_companion::Backing::Agent(String::new())));
        for tab in workspace.tabs.iter_mut().filter(|tab| tab.pending && !tab.kept()) {
            tab.id = new_id();
        }
    }
}

/// Gives every workspace of this machine an id, once per folder; remote workspaces a Mac showed from other servers stay
/// passing entries.
fn give_ids(kept: &mut Kept) {
    let mut folders: Vec<PathBuf> = Vec::new();
    for workspace in kept.workspaces.iter_mut().filter(|w| w.remote.is_none() && !w.owned()) {
        let folder = resolved(&workspace.folder);
        if folders.contains(&folder) {
            continue;
        }
        folders.push(folder.clone());
        workspace.folder = folder;
        workspace.id = new_id();
        if workspace.name.is_empty() {
            workspace.name = folder_name(&workspace.folder);
        }
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    kept.workspaces.retain(|w| {
        if !w.owned() {
            return true;
        }
        let first = !seen.contains(&w.folder);
        seen.push(w.folder.clone());
        first
    });
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// What the file and its backup hold, as far as this run wrote both.
#[derive(Default)]
pub(crate) struct Written(Vec<u8>);

impl Written {
    /// Writes `kept` to `file` and then to its backup, each replaced whole, unless both hold it already: what only a
    /// connected client says of a workspace changes `kept` but not the file.
    pub(crate) fn write(&mut self, file: &Path, kept: &Kept) -> std::io::Result<()> {
        let mut bytes = serde_json::to_vec_pretty(kept).map_err(std::io::Error::other)?;
        bytes.push(b'\n');
        if bytes == self.0 {
            return Ok(());
        }
        self.0.clear();
        ide_core::atomic_write::write(file, &bytes)?;
        match ide_core::atomic_write::write(&backup_of(file), &bytes) {
            Ok(()) => self.0 = bytes,
            Err(error) => {
                ide_core::diag::report("server", format!("the backup of the state was not refreshed: {error}"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
