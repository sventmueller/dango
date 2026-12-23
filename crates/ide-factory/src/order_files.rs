//! The files the app keeps for orders outside their worktrees (E219): drafts with the copies of the files they bring
//! along, the copies an order's agents read, a setup's trial run and the workflow file it writes. The app calls these
//! on a lane, never on the main thread (E197).

use std::io;
use std::path::{Path, PathBuf};

/// What a kept file is made from.
#[derive(Debug, Clone, Copy)]
pub enum Source<'a> {
    /// A copy of the file at this path.
    Copy(&'a Path),
    Bytes(&'a [u8]),
}

/// The bytes of `file` in each folder within `dir`, or why they cannot be read; a folder without one is skipped, and
/// there is none where `dir` is missing.
pub fn read_each(dir: &Path, file: &str) -> io::Result<Vec<io::Result<Vec<u8>>>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let missing = |error: &io::Error| matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory);
    Ok(entries
        .map(|entry| std::fs::read(entry?.path().join(file)))
        .filter(|read| !read.as_ref().is_err_and(missing))
        .collect())
}

/// Replaces `file` in `dir`, which it makes first, by `bytes` as [`ide_core::atomic_write::write`] does.
pub fn write_in(dir: &Path, file: &str, bytes: &[u8]) -> io::Result<()> {
    ide_core::atomic_write::write(&dir.join(file), bytes)
}

/// Puts `source` into `dir`, which it makes first, under `name` or, where that is taken, with a number before its
/// extension; the path it got.
pub fn put(dir: &Path, name: &str, source: Source<'_>) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let target = free_name(dir, name);
    match source {
        Source::Copy(path) => std::fs::copy(path, &target).map(drop)?,
        Source::Bytes(bytes) => std::fs::write(&target, bytes)?,
    }
    Ok(target)
}

/// The bytes of the file at `path`.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    std::fs::read(path)
}

/// The text of the file at `path`, if there is a readable one.
pub fn read_text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// Removes the folder `dir` with what it holds; a folder that is gone already is no error.
pub fn remove_dir(dir: &Path) -> io::Result<()> {
    gone(std::fs::remove_dir_all(dir))
}

/// Removes the file at `path`; a file that is gone already is no error.
pub fn remove_file(path: &Path) -> io::Result<()> {
    gone(std::fs::remove_file(path))
}

fn gone(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// A free name for `name` in `dir`: the name itself, else with a number before its extension.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map_or_else(|| "file".into(), |s| s.to_string_lossy().into_owned());
    let extension = path.extension().map(|x| x.to_string_lossy().into_owned());
    (1..)
        .map(|n| {
            let name = match (&extension, n) {
                (Some(x), 1) => format!("{stem}.{x}"),
                (None, 1) => stem.clone(),
                (Some(x), n) => format!("{stem} {n}.{x}"),
                (None, n) => format!("{stem} {n}"),
            };
            dir.join(name)
        })
        .find(|candidate| !candidate.exists())
        .unwrap_or_else(|| dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_name_gets_a_number_and_a_gone_folder_is_no_error() {
        let dir = std::env::temp_dir().join(format!("kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = put(&dir, "notes.md", Source::Bytes(b"a")).unwrap();
        let second = put(&dir, "notes.md", Source::Copy(&first)).unwrap();
        assert_eq!(second, dir.join("notes 2.md"));
        assert_eq!(read(&second).unwrap(), b"a");
        write_in(&dir.join("d-1"), "draft.json", b"{}").unwrap();
        std::fs::create_dir_all(dir.join("d-2/draft.json")).unwrap();
        std::fs::create_dir_all(dir.join("d-3")).unwrap();
        let (read, failed): (Vec<_>, Vec<_>) = read_each(&dir, "draft.json")
            .unwrap()
            .into_iter()
            .partition(Result::is_ok);
        assert_eq!(read.into_iter().map(Result::unwrap).collect::<Vec<_>>(), [b"{}"]);
        assert_eq!(failed.len(), 1, "one that is there and cannot be read is told");
        assert!(read_each(&dir.join("none"), "draft.json").unwrap().is_empty());
        assert!(read_each(&first, "draft.json").is_err(), "no folder");
        remove_dir(&dir).unwrap();
        remove_dir(&dir).unwrap();
        remove_file(&dir.join("none")).unwrap();
    }
}
