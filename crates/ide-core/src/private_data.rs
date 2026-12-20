//! The app's data folder for its user alone (E479): nobody else may enter it or read a file in it, whatever an older
//! version left.

use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The permissions of a new file in the data folder.
pub const FILE_MODE: u32 = 0o600;

/// What everyone but the owner may do.
const OTHERS: u32 = 0o077;

/// Makes `dir` if it is missing and lets nobody else enter it, which shuts off everything below at once.
pub fn close(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, Permissions::from_mode(0o700))
}

/// Takes the permissions of everyone else from the files and folders in `dir`, following no link; of its folders named
/// in `apart`, which hold whole projects or programs, only the folder itself. It goes on past what it cannot change
/// and then gives the first such error.
pub fn close_contents(dir: &Path, apart: &[&str]) -> io::Result<()> {
    let mut failed = None;
    let mut note = |path: &Path, error: io::Error| {
        if error.kind() != io::ErrorKind::NotFound {
            failed.get_or_insert_with(|| io::Error::new(error.kind(), format!("{}: {error}", path.display())));
        }
    };
    let mut folders: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                note(&folder, error);
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match close_one(&path) {
                Ok(true) => {
                    let whole = folder == dir && apart.iter().any(|name| entry.file_name() == *name);
                    if !whole {
                        folders.push(path);
                    }
                }
                Ok(false) => {}
                Err(error) => note(&path, error),
            }
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Closes the file or folder at `path`; whether it is a folder. Links, sockets and what belongs to another user stay
/// as they are, and so does a file with a second name, which may lie outside the data folder.
fn close_one(path: &Path) -> io::Result<bool> {
    let ours = |meta: &fs::Metadata| {
        meta.uid() == rustix::process::geteuid().as_raw() && (meta.is_dir() || (meta.is_file() && meta.nlink() == 1))
    };
    let found = fs::symlink_metadata(path)?;
    if !ours(&found) {
        return Ok(false);
    }
    if found.mode() & OTHERS != 0 {
        let opened = File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let meta = opened.metadata()?;
        if !ours(&meta) {
            return Ok(false);
        }
        opened.set_permissions(Permissions::from_mode(meta.mode() & 0o7777 & !OTHERS))?;
    }
    Ok(found.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().mode() & 0o777
    }

    fn file(path: &Path, mode: u32) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
        fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn what_an_older_version_left_open_is_closed_and_links_lead_nowhere() {
        let scratch = crate::testing::scratch("private-data");
        let (data, outside) = (scratch.join("data"), scratch.join("outside"));
        file(&data.join("state.json"), 0o644);
        file(&data.join("threads/deep/one.json"), 0o664);
        file(&data.join("runs/hook.sh"), 0o755);
        file(&data.join("worktrees/app/run.sh"), 0o755);
        file(&outside.join("theirs.txt"), 0o644);
        fs::set_permissions(&outside, Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&data, Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink(&outside, data.join("folder-link")).unwrap();
        std::os::unix::fs::symlink(outside.join("theirs.txt"), data.join("file-link")).unwrap();
        fs::hard_link(outside.join("theirs.txt"), data.join("second-name")).unwrap();

        close(&data).unwrap();
        close_contents(&data, &["worktrees"]).unwrap();
        for (path, expected) in [
            ("", 0o700),
            ("state.json", 0o600),
            ("threads", 0o700),
            ("threads/deep", 0o700),
            ("threads/deep/one.json", 0o600),
            ("runs/hook.sh", 0o700),
            ("worktrees", 0o700),
            ("worktrees/app/run.sh", 0o755),
        ] {
            assert_eq!(mode(&data.join(path)), expected, "{path}");
        }
        assert_eq!(mode(&outside), 0o755, "no link is followed");
        assert_eq!(mode(&outside.join("theirs.txt")), 0o644);
    }

    #[test]
    fn a_missing_folder_is_made_for_the_user_alone() {
        let scratch = crate::testing::scratch("private-data-new");
        let data = scratch.join("share/app");
        close(&data).unwrap();
        assert_eq!(mode(&data), 0o700);
        close_contents(&data, &[]).unwrap();
        assert!(close_contents(&scratch.join("missing"), &[]).is_ok());
    }
}
