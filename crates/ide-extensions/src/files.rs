//! The files of a package: paths that stay inside it, bounded reads, a copy of a folder, and the digest over all of them.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use ide_core::Cancel;
use ide_core::small_file::{self, Links};
use ide_net::unpack::Limits;
use sha2::{Digest as _, Sha256};

use crate::error::Error;
use crate::id::Digest;

/// What a package may unpack to (E535); the largest one looked at has 5,250 files, and grammars reach tens of megabytes.
pub(crate) const LIMITS: Limits = Limits {
    bytes: 512 * 1024 * 1024,
    entries: 40_000,
};

/// The most a file may have that is read as text.
pub(crate) const LONGEST_TEXT: u64 = 16 * 1024 * 1024;

/// The file Finder writes into folders the user looks at, which is no part of a package.
const FINDER: &str = ".DS_Store";

/// The top folders a project's own folder has that are no part of its package; hidden ones are left out as well.
const NOT_PACKAGED: [&str; 2] = ["node_modules", "target"];

/// The path a package gives as `text`, relative to its folder; none if it is absolute, leaves the folder or is empty.
pub(crate) fn inside(text: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in Path::new(text).components() {
        match part {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!path.as_os_str().is_empty() && !text.contains('\0')).then_some(path)
}

/// The bytes of the regular file `relative` in `root`, at most `limit`.
pub(crate) fn read(root: &Path, relative: &Path, limit: u64) -> io::Result<Vec<u8>> {
    small_file::read(&root.join(relative), limit, Links::Refuse)
}

/// The text of the file `relative` in `root`, without a byte order mark.
pub(crate) fn read_text(root: &Path, relative: &Path) -> io::Result<String> {
    let bytes = read(root, relative, LONGEST_TEXT)?;
    let text = String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => text,
    })
}

/// The entries of the folder `relative` in `root` that `wanted` accepts, sorted; none where there is no such folder.
pub(crate) fn listed(root: &Path, relative: &str, wanted: impl Fn(&Path) -> bool) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(root.join(relative)) {
        Ok(entries) => entries,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = Path::new(relative).join(entry?.file_name());
        if wanted(&path) {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

/// Copies the package in the folder `from` into the existing empty folder `to`, without hidden entries, links and what
/// is no part of a package; more than `limits` is refused.
pub(crate) fn copy(from: &Path, to: &Path, limits: Limits, cancel: &Cancel) -> Result<(), Error> {
    let mut folders = vec![PathBuf::new()];
    let (mut bytes, mut entries) = (0u64, 0usize);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(from.join(&folder))? {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let entry = entry?;
            let name = entry.file_name();
            let kind = entry.file_type()?;
            let is_built = folder.as_os_str().is_empty() && NOT_PACKAGED.iter().any(|other| name == *other);
            if is_built || name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let path = folder.join(&name);
            entries += 1;
            if entries > limits.entries {
                return Err(Error::Refused(format!(
                    "the folder has more than {} files",
                    limits.entries
                )));
            }
            if kind.is_dir() {
                fs::create_dir(to.join(&path))?;
                folders.push(path);
            } else if kind.is_file() {
                let (file, _) = small_file::open(&from.join(&path), Links::Refuse)?;
                let mut target = OpenOptions::new().write(true).create_new(true).open(to.join(&path))?;
                bytes += io::copy(&mut file.take(limits.bytes - bytes + 1), &mut target)?;
                if bytes > limits.bytes {
                    return Err(Error::Refused(format!(
                        "the folder is larger than {} bytes",
                        limits.bytes
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Whether the files are handed to the disk while they are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flush {
    Yes,
    No,
}

/// The digest over the names and contents of all files in `root`, in the order of their names. A link or anything else
/// that is no file or folder is refused, since no package has one.
pub(crate) fn digest(root: &Path, flush: Flush, cancel: &Cancel) -> Result<Digest, Error> {
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root.join(&folder))? {
            let entry = entry?;
            let path = folder.join(entry.file_name());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(path);
            } else if !kind.is_file() {
                return Err(Error::Refused(format!("{} is no plain file", path.display())));
            } else if entry.file_name() != FINDER {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut all = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    for path in files {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let (mut file, _) = small_file::open(&root.join(&path), Links::Refuse)?;
        let own = hash(&mut file, &mut buffer)?;
        if flush == Flush::Yes {
            hand_over(&file)?;
        }
        let name = path.as_os_str().as_encoded_bytes();
        all.update((name.len() as u64).to_le_bytes());
        all.update(name);
        all.update(own);
    }
    Ok(Digest::of(all))
}

fn hash(file: &mut File, buffer: &mut [u8]) -> io::Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    loop {
        let read = file.read(buffer)?;
        if read == 0 {
            return Ok(hasher.finalize().into());
        }
        hasher.update(&buffer[..read]);
    }
}

/// Hands `file` to the drive without emptying its cache, which std's `sync_all` does on macOS for each file at a cost of
/// milliseconds; the record written last does that once for all.
fn hand_over(file: &File) -> io::Result<()> {
    Ok(rustix::fs::fsync(file)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::scratch;

    fn digest_of(root: &Path) -> Digest {
        digest(root, Flush::Yes, &Cancel::new()).unwrap()
    }

    #[test]
    fn a_path_stays_in_its_package() {
        assert_eq!(inside("./icons/a.svg"), Some("icons/a.svg".into()));
        for bad in ["", ".", "/etc/passwd", "../x", "a/../../x", "a\0b"] {
            assert_eq!(inside(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_digest_follows_names_and_contents_but_not_finder() {
        let dir = scratch("extensions-digest");
        fs::create_dir(dir.join("a")).unwrap();
        fs::write(dir.join("a/b"), "c").unwrap();
        let first = digest_of(&dir);
        fs::write(dir.join("a/.DS_Store"), "x").unwrap();
        assert_eq!(digest_of(&dir), first);
        fs::write(dir.join("a/b"), "d").unwrap();
        let changed = digest_of(&dir);
        assert_ne!(changed, first);
        fs::rename(dir.join("a/b"), dir.join("a/e")).unwrap();
        assert_ne!(digest_of(&dir), changed);
        std::os::unix::fs::symlink("e", dir.join("a/link")).unwrap();
        assert!(matches!(
            digest(&dir, Flush::No, &Cancel::new()),
            Err(Error::Refused(_))
        ));
    }

    #[test]
    fn a_copy_leaves_out_what_is_no_part_of_the_package() {
        let (from, to) = (scratch("extensions-copy-from"), scratch("extensions-copy-to"));
        for folder in [".git", "node_modules/x", "themes"] {
            fs::create_dir_all(from.join(folder)).unwrap();
        }
        for file in [".git/config", "node_modules/x/y.js", "themes/a.json", ".env", "b"] {
            fs::write(from.join(file), "text").unwrap();
        }
        std::os::unix::fs::symlink("/etc/passwd", from.join("themes/door")).unwrap();
        copy(&from, &to, LIMITS, &Cancel::new()).unwrap();
        assert_eq!(fs::read(to.join("themes/a.json")).unwrap(), b"text");
        assert!(to.join("b").is_file());
        for gone in [".git", "node_modules", ".env", "themes/door"] {
            assert!(fs::symlink_metadata(to.join(gone)).is_err(), "{gone}");
        }
    }

    #[test]
    fn a_copy_past_its_limits_is_refused() {
        let from = scratch("extensions-copy-large");
        fs::write(from.join("a"), "12345").unwrap();
        fs::write(from.join("b"), "12345").unwrap();
        for limits in [Limits { bytes: 9, entries: 9 }, Limits { bytes: 99, entries: 1 }] {
            let to = scratch("extensions-copy-limit");
            let result = copy(&from, &to, limits, &Cancel::new());
            assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
        }
    }
}
