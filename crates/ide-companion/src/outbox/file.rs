//! The outbox's file on disk: replaced whole through a file beside it (E413), and the images no prompt needs any more
//! swept away.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Replaces the file at `path` with `bytes` through a file beside it, so a crash leaves the old or the new content;
/// empty `bytes` remove the file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if bytes.is_empty() {
        return match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let beside = path.with_extension("json.new");
    let mut file = std::fs::File::create(&beside)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&beside, path)
}

/// Where a file at `path` that does not parse is moved at `now`, in milliseconds since 1970.
pub(super) fn aside(path: &Path, now: f64) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{name}.unreadable-{now:.0}"))
}

/// Removes the files in `folder` that are not in `kept` and older than `age`, so an image attached a moment ago and
/// not sent yet stays.
pub fn sweep(folder: &Path, kept: &HashSet<PathBuf>, age: Duration) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let old = (entry.metadata().and_then(|meta| meta.modified()).ok())
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|since| since >= age);
        if old && !kept.contains(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}
