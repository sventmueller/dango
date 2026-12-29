//! The outbox's file and those beside it, none of which may enter a backup of the iPhone: what waits for the central
//! agent goes over the direct connection alone (docs/phase-43.md, E649).

use std::io;
use std::path::{Path, PathBuf};

use ide_companion::outbox::{Outbox, write_atomic};

/// Replaces the outbox's file at `path` with `bytes` and has `leave_out` keep the new one out of the backups, as what
/// the replaced file was marked with goes with it.
pub(crate) fn write(path: &Path, bytes: &[u8], leave_out: impl Fn(&Path)) -> io::Result<()> {
    write_atomic(path, bytes)?;
    if !bytes.is_empty() {
        leave_out(path);
    }
    Ok(())
}

/// The outbox at `path`, after `leave_out` kept every file with prompts out of the backups: also one put aside as
/// damaged, and those an earlier run ended before it could mark.
pub(crate) fn load(path: &Path, now: f64, leave_out: impl Fn(&Path)) -> io::Result<Outbox> {
    let outbox = Outbox::load(path, now)?;
    match all(path) {
        Ok(files) => files.iter().for_each(|file| leave_out(file)),
        Err(why) => crate::diag::failed("looking for the files of the outbox", &why),
    }
    Ok(outbox)
}

/// The outbox's file at `path` and what is named after it: one not renamed to it yet and those put aside.
fn all(path: &Path) -> io::Result<Vec<PathBuf>> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(Vec::new());
    };
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(why) => return Err(why),
    };
    let name = name.to_string_lossy();
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(&*name) {
            found.push(entry.path());
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn every_file_with_prompts_is_left_out_of_the_backups() {
        let folder = std::env::temp_dir().join(format!("outbox-files-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("outbox.json");
        let marked = RefCell::new(Vec::new());
        let mark = |file: &Path| {
            assert!(file.exists());
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            marked.borrow_mut().push(name);
        };
        let taken = || {
            let mut names = marked.take();
            names.sort();
            names
        };

        assert!(load(&folder.join("none/outbox.json"), 1.0, mark).unwrap().is_empty());
        for _ in 0..2 {
            write(&path, b"{", mark).unwrap();
            assert_eq!(taken(), ["outbox.json"], "each write makes a new file");
        }
        std::fs::write(folder.join("outbox.json.new"), b"{").unwrap();
        std::fs::write(folder.join("hub.json"), b"{").unwrap();
        assert!(load(&path, 5000.0, mark).unwrap().is_empty());
        assert_eq!(taken(), ["outbox.json.new", "outbox.json.unreadable-5000"]);

        write(&path, b"", mark).unwrap();
        assert!(taken().is_empty(), "nothing is left of it");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
