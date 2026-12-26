//! What tells whether a file changed since it was last read, without reading it: one `stat` instead of a read and a
//! parse, for files the main thread asks about many times a second, such as the settings and the trusted folders.

use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

/// A file's identity, size and times of change; a file replaced by a rename is a new file, so it has a new identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stamp {
    inode: u64,
    len: u64,
    modified: Option<SystemTime>,
    /// When the system last noted a change of the file or of its own data, such as its permissions; unlike the time of
    /// change, no program can set it back.
    changed: (i64, i64),
}

impl Stamp {
    /// The stamp of the file at `path`; `None` if there is none or it cannot be asked.
    pub fn of(path: &Path) -> Option<Stamp> {
        std::fs::metadata(path).ok().map(|metadata| Stamp::from(&metadata))
    }

    /// Whether `other` is this file as last written, which may since have got another name or other permissions.
    pub fn is_same_write(&self, other: &Stamp) -> bool {
        (self.inode, self.len, self.modified) == (other.inode, other.len, other.modified)
    }
}

impl From<&Metadata> for Stamp {
    fn from(metadata: &Metadata) -> Stamp {
        Stamp {
            inode: metadata.ino(),
            len: metadata.len(),
            modified: metadata.modified().ok(),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_replaced_by_a_rename_has_a_new_stamp_even_with_the_same_size() {
        let dir = crate::testing::scratch("stamp");
        let path = dir.join("a.json");
        std::fs::write(&path, "{}").unwrap();
        let first = Stamp::of(&path).unwrap();
        assert_eq!(Stamp::of(&path), Some(first));
        let other = dir.join("b.json");
        std::fs::write(&other, "[]").unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert_ne!(Stamp::of(&path), Some(first));
        assert_eq!(Stamp::of(&dir.join("missing")), None);
    }

    #[test]
    fn a_write_that_keeps_size_and_time_has_a_new_stamp_and_a_new_name_is_the_same_write() {
        let dir = crate::testing::scratch("stamp-kept");
        let path = dir.join("a.txt");
        std::fs::write(&path, "abc").unwrap();
        let first = Stamp::of(&path).unwrap();
        let time = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, "def").unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(time).unwrap();
        assert_ne!(Stamp::of(&path), Some(first));
        let before = Stamp::of(&path).unwrap();
        std::fs::rename(&path, dir.join("b.txt")).unwrap();
        let renamed = Stamp::of(&dir.join("b.txt")).unwrap();
        assert!(renamed.is_same_write(&before));
        std::fs::write(dir.join("b.txt"), "longer").unwrap();
        assert!(!Stamp::of(&dir.join("b.txt")).unwrap().is_same_write(&before));
    }
}
