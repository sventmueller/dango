//! Reading a small file in a folder the app does not control, such as `.git/HEAD` in an unpacked archive: there a named
//! pipe would hold an open until something writes to it, a link to `/dev/zero` would never end and a huge file would
//! take all memory, so only a regular file of a bounded size is read.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// What becomes of a symbolic link as the last part of the path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links {
    /// It is refused, as git's own pointer files are never links.
    Refuse,
    /// The file it points to is read, if that is a regular file.
    Follow,
}

/// The bytes of the regular file `path`; a pipe, socket, device or folder is refused, as is a file of more than
/// `limit` bytes.
pub fn read(path: &Path, limit: u64, links: Links) -> io::Result<Vec<u8>> {
    let (file, length) = open(path, links)?;
    if length > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

/// The regular file `path` opened for reading, with its length, for a caller that reads only part of it; refused as
/// [`read`] refuses it, but for its size.
pub fn open(path: &Path, links: Links) -> io::Result<(File, u64)> {
    let mut flags = libc::O_NONBLOCK;
    if links == Links::Refuse {
        flags |= libc::O_NOFOLLOW;
    }
    let file = OpenOptions::new().read(true).custom_flags(flags).open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
    }
    Ok((file, meta.len()))
}

/// The text of the regular file `path`, refused as [`read`] refuses it or when it is not UTF-8.
pub fn read_to_string(path: &Path, limit: u64, links: Links) -> io::Result<String> {
    String::from_utf8(read(path, limit, links)?).map_err(|_| io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_regular_file_within_the_limit_is_read_and_a_larger_one_refused() {
        let dir = crate::testing::scratch("small-file");
        let path = dir.join("HEAD");
        std::fs::write(&path, "ref: refs/heads/main\n").unwrap();
        assert_eq!(
            read_to_string(&path, 64, Links::Refuse).unwrap(),
            "ref: refs/heads/main\n"
        );
        let refused = read(&path, 8, Links::Refuse).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::FileTooLarge);
        let missing = read(&dir.join("gone"), 8, Links::Refuse).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_named_pipe_is_refused_without_waiting_for_a_writer() {
        let dir = crate::testing::scratch("small-file-fifo");
        let path = dir.join("HEAD");
        crate::testing::named_pipe(&path);
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(read(&path, 4096, Links::Follow).map_err(|e| e.kind())));
        let result = receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the read waited for a writer");
        assert_eq!(result, Err(io::ErrorKind::InvalidInput));
    }

    #[test]
    fn a_device_is_refused_and_a_link_only_when_links_are() {
        let dir = crate::testing::scratch("small-file-link");
        let link = dir.join("HEAD");
        std::os::unix::fs::symlink("/dev/zero", &link).unwrap();
        assert!(read(&link, 4096, Links::Refuse).is_err());
        assert_eq!(
            read(&link, 4096, Links::Follow).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let file = dir.join("file");
        std::fs::write(&file, "x").unwrap();
        let to_file = dir.join("to-file");
        std::os::unix::fs::symlink(&file, &to_file).unwrap();
        assert!(read(&to_file, 4096, Links::Refuse).is_err());
        assert_eq!(read(&to_file, 4096, Links::Follow).unwrap(), b"x");
    }
}
