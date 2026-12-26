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
pub fn aside(path: &Path, now: f64) -> PathBuf {
    path.with_file_name(format!("{}{now:.0}", aside_prefix(path)))
}

/// What the name of a file put aside starts with, before the time.
fn aside_prefix(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{name}.unreadable-")
}

/// The files at `path` that were moved [`aside`] and still have the name they got there.
pub fn asides(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let entries = match path.parent().map(std::fs::read_dir) {
        Some(Ok(entries)) => entries,
        Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => return Ok(Vec::new()),
    };
    let prefix = aside_prefix(path);
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        let is_aside = (entry.file_name().to_str())
            .and_then(|name| name.strip_prefix(&prefix))
            .is_some_and(|time| !time.is_empty() && time.bytes().all(|b| b.is_ascii_digit()));
        if is_aside {
            found.push(entry.path());
        }
    }
    Ok(found)
}

/// Removes the files in `folder` that are not in `kept` and older than `age`, so an image attached a moment ago and
/// not sent yet stays.
pub fn sweep(folder: &Path, kept: &HashSet<PathBuf>, age: Duration) {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            eprintln!("outbox: {}: {error}", folder.display());
            return;
        }
    };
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
