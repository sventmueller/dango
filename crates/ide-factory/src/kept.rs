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
    /// These bytes.
    Bytes(&'a [u8]),
}

/// The bytes of `file` in each folder within `dir`; a folder without a readable one is skipped.
pub fn read_each(dir: &Path, file: &str) -> Vec<Vec<u8>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| std::fs::read(entry.path().join(file)).ok())
        .collect()
}

/// Writes `bytes` to `file` in `dir`, which it makes first, through a temporary file, so a reader never sees half.
pub fn write_in(dir: &Path, file: &str, bytes: &[u8]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let temporary = dir.join(format!(".{file}.tmp"));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, dir.join(file))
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

/// Writes `text` to the file at `path`, making its folder first.
pub fn write_text(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(path, text)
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
        assert_eq!(read_each(&dir, "draft.json"), vec![b"{}".to_vec()]);
        remove_dir(&dir).unwrap();
        remove_dir(&dir).unwrap();
        remove_file(&dir.join("none")).unwrap();
    }
}
