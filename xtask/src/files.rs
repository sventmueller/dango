//! `std::fs` with the path in every error.

use std::fs;
use std::path::{Path, PathBuf};

fn at<T>(path: &Path, result: std::io::Result<T>) -> Result<T, String> {
    result.map_err(|e| format!("{}: {e}", path.display()))
}

pub(crate) fn write(path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> Result<(), String> {
    at(path.as_ref(), fs::write(path.as_ref(), content))
}

pub(crate) fn read(path: impl AsRef<Path>) -> Result<Vec<u8>, String> {
    at(path.as_ref(), fs::read(path.as_ref()))
}

pub(crate) fn read_to_string(path: impl AsRef<Path>) -> Result<String, String> {
    at(path.as_ref(), fs::read_to_string(path.as_ref()))
}

pub(crate) fn read_dir(path: impl AsRef<Path>) -> Result<fs::ReadDir, String> {
    at(path.as_ref(), fs::read_dir(path.as_ref()))
}

/// What lies in the folder at `path`, sorted; nothing where it is missing. A folder that cannot be read is an error, as a
/// check would pass over what it holds.
pub(crate) fn entries(path: &Path) -> Result<Vec<PathBuf>, String> {
    let listed = match fs::read_dir(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        listed => listed.and_then(|entries| entries.map(|entry| entry.map(|entry| entry.path())).collect()),
    };
    let mut paths: Vec<PathBuf> = at(path, listed)?;
    paths.sort();
    Ok(paths)
}

pub(crate) fn create_dir_all(path: impl AsRef<Path>) -> Result<(), String> {
    at(path.as_ref(), fs::create_dir_all(path.as_ref()))
}

pub(crate) fn remove_dir_all(path: impl AsRef<Path>) -> Result<(), String> {
    at(path.as_ref(), fs::remove_dir_all(path.as_ref()))
}

pub(crate) fn remove_file(path: impl AsRef<Path>) -> Result<(), String> {
    at(path.as_ref(), fs::remove_file(path.as_ref()))
}

pub(crate) fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<(), String> {
    at(from.as_ref(), fs::rename(from.as_ref(), to.as_ref()))
}

pub(crate) fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<u64, String> {
    at(from.as_ref(), fs::copy(from.as_ref(), to.as_ref()))
}

/// A folder only its owner can enter.
pub(crate) fn create_private_dir(path: impl AsRef<Path>) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    at(path.as_ref(), builder.create(path.as_ref()))
}

pub(crate) fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    create_dir_all(to)?;
    for entry in read_dir(from)? {
        let entry = entry.map_err(|e| format!("{}: {e}", from.display()))?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_cannot_be_read_is_an_error_and_a_missing_one_is_empty() {
        let folder = crate::shell::fake::scratch("entries");
        fs::write(folder.join("b"), "").unwrap();
        fs::write(folder.join("a"), "").unwrap();
        assert_eq!(entries(&folder).unwrap(), [folder.join("a"), folder.join("b")]);
        assert_eq!(entries(&folder.join("missing")).unwrap(), Vec::<PathBuf>::new());
        assert!(
            entries(&folder.join("a"))
                .unwrap_err()
                .starts_with(&folder.join("a").display().to_string())
        );
    }
}
