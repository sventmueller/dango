//! The mark every file of a remote workspace's copy carries (E207): the file's mode on the server, as an extended
//! attribute, since the copy itself is read-only and never executable. The editor tells by it a file of the copy from a
//! file that is read-only on this Mac.

use std::io;
use std::path::Path;

/// The extended attribute that holds the mode there, in octal digits.
pub const NAME: &str = "local.ide.copy-mode";

/// Marks the file at `path` as a copy of one whose mode there is `mode`; the file must still be writable.
pub fn set(path: &Path, mode: u32) -> io::Result<()> {
    rustix::fs::lsetxattr(
        path,
        NAME,
        format!("{:o}", mode & 0o7777).as_bytes(),
        rustix::fs::XattrFlags::empty(),
    )
    .map_err(io::Error::from)
}

/// Takes the mark off `file`, which took over the attributes of another file and is itself in no copy.
pub fn clear(file: &std::fs::File) {
    // It fails where there is no mark, which is what was asked for.
    let _ = rustix::fs::fremovexattr(file, NAME);
}

/// The mode there of the file at `path` if it is a file of a copy, following symbolic links.
pub fn mode(path: &Path) -> Option<u32> {
    let mut buffer = [0u8; 16];
    let read = rustix::fs::getxattr(path, NAME, &mut buffer[..]).ok()?;
    let text = std::str::from_utf8(buffer.get(..read)?).ok()?;
    u32::from_str_radix(text, 8).ok()
}

/// Whether the file at `path` is a file of a copy that may be written there.
pub fn writable_there(path: &Path) -> Option<bool> {
    mode(path).map(|mode| mode & 0o222 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_file_says_its_mode_there() {
        let dir = ide_core::testing::scratch("copy-mark");
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(mode(&file), None);
        match set(&file, 0o100_644) {
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                eprintln!("skipped: {} keeps no extended attributes of a user", dir.display());
                return;
            }
            set => set.unwrap(),
        }
        assert_eq!(mode(&file), Some(0o644));
        assert_eq!(writable_there(&file), Some(true));
        set(&file, 0o444).unwrap();
        assert_eq!(writable_there(&file), Some(false));
        clear(&std::fs::File::open(&file).unwrap());
        assert_eq!(mode(&file), None);
    }
}
