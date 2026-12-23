//! A file as the document reads and writes it: decoding, what makes a file read-only, its identity and its stamp, and
//! a write that leaves either the old file or the new one, or where only the file itself can be written, the old
//! content in a file beside it.

use std::fs::{self, File, Metadata};
use std::io::{self, Read};
#[cfg(test)]
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use splat_file_state::{Encoding, FileFormat, Fingerprint, Stamp};

use crate::charset::{Charset, Unmappable};
use crate::store::Checksum;

mod exchange;
mod write;

#[cfg(test)]
pub(crate) use exchange::Moment;
pub(crate) use exchange::{Expected, Pause, WriteError};
pub(crate) use write::{write, write_over, write_with};

/// The largest file a document opens.
pub(crate) const MAX_FILE_BYTES: u64 = 512 << 20;

/// The size from which a file opens read-only, without colours, folds and language server (E235).
pub const LARGE_FILE_BYTES: u64 = 20 << 20;

/// The characters of a line from which its file opens as a large one (E235): TextKit lays out a paragraph whole on
/// every keystroke, about 300 ms for a minified line of 1 MB.
pub const LONG_LINE_CHARS: usize = 10_000;

/// How much of a file is looked at for a NUL byte, as Git does to tell binary files from text.
const BINARY_PROBE: usize = 8000;

/// Why a document may not be edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadOnly {
    /// The file holds a NUL byte near its start; its text is shown with replacement characters and never saved.
    Binary,
    /// The file is neither UTF-8 nor UTF-16 with a byte order mark; its text is shown with replacement characters and
    /// never saved, since guessing the encoding would corrupt it.
    Undecodable,
    /// The file allows no one to write it.
    Protected,
    /// The file is in the copy of a remote workspace (E207), and no way to its server is open.
    Copy,
    /// The file is in the copy of a remote workspace and allows no one to write it there.
    ProtectedThere,
    /// The user asked for it.
    Requested,
    /// The file is at least `LARGE_FILE_BYTES` long (E235).
    Large,
    /// A line of the file is longer than `LONG_LINE_CHARS` (E235).
    LongLines,
}

impl ReadOnly {
    /// Whether the text shown differs from the file, so that no save may write it.
    pub fn is_lossy(self) -> bool {
        matches!(self, ReadOnly::Binary | ReadOnly::Undecodable)
    }

    /// Whether the file's permissions say so, here or on the server, rather than its content or the user.
    pub(crate) fn is_permission(self) -> bool {
        matches!(self, ReadOnly::Protected | ReadOnly::Copy | ReadOnly::ProtectedThere)
    }
}

/// A version of a file as read: its text without the byte order mark, its format, and its stamp and fingerprint to
/// tell later versions from it.
#[derive(Debug, Clone)]
pub struct FileContent {
    /// The text, with its line breaks as the file has them.
    pub text: String,
    /// Encoding and byte order mark.
    pub(crate) format: FileFormat,
    /// Why the document of this file may not be edited, if it may not.
    pub(crate) read_only: Option<ReadOnly>,
    /// Modification time and size when read.
    pub(crate) stamp: Stamp,
    /// The fingerprint of the bytes read.
    pub(crate) fingerprint: Fingerprint,
    /// The SHA-256 of the bytes read, which a server compares with its file before a save replaces it (E211).
    pub(crate) checksum: Checksum,
    /// The file is in the copy of a remote workspace, written on its server (E207).
    pub(crate) copy: bool,
    /// The encoding the user chose for the file and its text was read in (E346).
    pub(crate) charset: Option<Charset>,
}

impl FileContent {
    /// Reads the file at `path`, following symbolic links. A file that changes while it is read is read again.
    pub fn read(path: &Path) -> io::Result<FileContent> {
        FileContent::read_as(path, None)
    }

    /// Reads the file at `path` as `read` does, in `charset` where the user chose one; bytes that are no text in it
    /// open read-only as if none had been chosen.
    pub fn read_as(path: &Path, charset: Option<Charset>) -> io::Result<FileContent> {
        ide_core::main_guard::blocking("reading a file");
        // Opening a named pipe waits until a program writes into it, so only files and folders are opened.
        let kind = fs::metadata(path)?.file_type();
        if !kind.is_file() && !kind.is_dir() {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let mut file = File::open(path)?;
        let mut tries = 0;
        loop {
            let before = file.metadata()?;
            if before.is_dir() {
                return Err(io::Error::from(io::ErrorKind::IsADirectory));
            }
            if before.len() > MAX_FILE_BYTES {
                return Err(io::Error::from(io::ErrorKind::FileTooLarge));
            }
            let mut bytes = Vec::with_capacity(usize::try_from(before.len()).unwrap_or(0));
            io::Seek::rewind(&mut file)?;
            (&mut file).take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
            if u64::try_from(bytes.len()).is_ok_and(|len| len > MAX_FILE_BYTES) {
                return Err(io::Error::from(io::ErrorKind::FileTooLarge));
            }
            let after = file.metadata()?;
            tries += 1;
            let settled =
                stamp_of(&before) == stamp_of(&after) && u64::try_from(bytes.len()).is_ok_and(|len| len == after.len());
            if settled || tries == 3 {
                let (protected, copy) = protection(path, &after);
                let mut content = match charset {
                    Some(charset) => FileContent::decode_as(bytes, stamp_of(&after), protected, charset),
                    None => FileContent::decode(bytes, stamp_of(&after), protected),
                };
                content.copy = copy;
                return Ok(content);
            }
        }
    }

    /// The content of a file that holds `bytes` in `charset`, or as `decode` reads it if they are no text in it.
    pub(crate) fn decode_as(
        bytes: Vec<u8>,
        stamp: Stamp,
        protected: Option<ReadOnly>,
        charset: Charset,
    ) -> FileContent {
        let Some(text) = charset.decode(&bytes) else {
            return FileContent::decode(bytes, stamp, protected);
        };
        FileContent {
            fingerprint: Fingerprint::of(&bytes),
            checksum: Checksum::of(&bytes),
            text,
            format: FileFormat::default(),
            read_only: protected,
            stamp,
            copy: false,
            charset: Some(charset),
        }
    }

    /// The encoding the text was read in, where the user chose one.
    pub fn charset(&self) -> Option<Charset> {
        self.charset
    }

    /// The content of a file that holds `bytes`.
    pub(crate) fn decode(bytes: Vec<u8>, stamp: Stamp, protected: Option<ReadOnly>) -> FileContent {
        let fingerprint = Fingerprint::of(&bytes);
        let checksum = Checksum::of(&bytes);
        let wide = bytes.starts_with(b"\xFF\xFE") || bytes.starts_with(b"\xFE\xFF");
        let binary = !wide && bytes[..bytes.len().min(BINARY_PROBE)].contains(&0);
        let kept = (wide || std::str::from_utf8(&bytes).is_err()).then(|| bytes.clone());
        let (format, text, lossy) = match Encoding::read(bytes) {
            Some((encoding, text)) => {
                let (format, body) = FileFormat::of(&text);
                let text = if format.bom { body.to_string() } else { text };
                (FileFormat { encoding, ..format }, text, None)
            }
            None => {
                let bytes = kept.unwrap_or_default();
                let why = if binary {
                    ReadOnly::Binary
                } else {
                    ReadOnly::Undecodable
                };
                (
                    FileFormat::default(),
                    String::from_utf8_lossy(&bytes).into_owned(),
                    Some(why),
                )
            }
        };
        let read_only = lossy.or(binary.then_some(ReadOnly::Binary)).or(protected);
        FileContent {
            text,
            format,
            read_only,
            stamp,
            fingerprint,
            checksum,
            copy: false,
            charset: None,
        }
    }
}

/// The bytes a file in `format` holds for `text`. Line breaks are written as the text has them, so a save changes
/// only what was edited and the file afterwards holds exactly the text.
pub(crate) fn encode(format: FileFormat, text: &str) -> Vec<u8> {
    FileFormat { crlf: false, ..format }.encode(text)
}

/// `encode`, in `charset` where the user chose one, which names the first character it cannot write.
pub(crate) fn encode_as(format: FileFormat, charset: Option<Charset>, text: &str) -> Result<Vec<u8>, Unmappable> {
    match charset {
        Some(charset) => charset.encode(text),
        None => Ok(encode(format, text)),
    }
}

/// The stamp of the file at `path` now, following symbolic links; unreachable if there is none.
pub(crate) fn stamp(path: &Path) -> Stamp {
    fs::metadata(path).map_or(Stamp::UNREACHABLE, |meta| stamp_of(&meta))
}

fn stamp_of(meta: &Metadata) -> Stamp {
    meta.modified()
        .map_or(Stamp::UNREACHABLE, |modified| Stamp::new(modified, meta.len()))
}

/// Why the permissions of the file at `path`, read as `meta`, keep it from being written, if they do, and whether it
/// is in a remote workspace's copy: such a file is read-only here, is written on the server, and says by its mark
/// whether it may be there.
fn protection(path: &Path, meta: &Metadata) -> (Option<ReadOnly>, bool) {
    if meta.permissions().mode() & 0o222 != 0 {
        return (None, false);
    }
    match ide_mirror::copy_mark::writable_there(path) {
        Some(true) => (None, true),
        Some(false) => (Some(ReadOnly::ProtectedThere), true),
        None => (Some(ReadOnly::Protected), false),
    }
}

/// Why the file at `path` may not be written here, if it may not; an error where there is none.
pub(crate) fn write_protection(path: &Path) -> io::Result<Option<ReadOnly>> {
    let (protected, copy) = protection(path, &fs::metadata(path)?);
    Ok(protected.or(copy.then_some(ReadOnly::Copy)))
}

/// What tells two paths to one file apart from two files: on a volume that ignores case, through symbolic or hard
/// links, both paths give the same key.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FileKey {
    device: u64,
    inode: u64,
}

#[cfg(test)]
impl FileKey {
    /// The key of the file at `path`, following symbolic links.
    pub(crate) fn of(path: &Path) -> io::Result<FileKey> {
        let meta = fs::metadata(path)?;
        Ok(FileKey {
            device: meta.dev(),
            inode: meta.ino(),
        })
    }
}

/// The file a save through `path` writes: the end of its symbolic links, spelled as the volume spells it, so a
/// save neither replaces a link by a file nor renames a file on a volume that ignores case.
pub(crate) fn save_target(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(real) => Ok(real),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut current = path.to_path_buf();
            for _ in 0..40 {
                match fs::symlink_metadata(&current) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        let link = fs::read_link(&current)?;
                        current = current.parent().unwrap_or(Path::new("/")).join(link);
                    }
                    _ => break,
                }
            }
            let name = current
                .file_name()
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
            let folder = current
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            Ok(fs::canonicalize(folder)?.join(name))
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    pub(crate) use ide_core::testing::scratch;

    fn content(bytes: &[u8]) -> FileContent {
        FileContent::decode(bytes.to_vec(), Stamp::UNREACHABLE, None)
    }

    #[test]
    fn text_keeps_its_line_breaks_and_loses_only_the_byte_order_mark() {
        let read = content("\u{FEFF}a\r\nb\nc\r".as_bytes());
        assert_eq!(read.text, "a\r\nb\nc\r");
        assert!(read.format.bom);
        assert_eq!(read.read_only, None);
        assert_eq!(encode(read.format, &read.text), "\u{FEFF}a\r\nb\nc\r".as_bytes());
    }

    #[test]
    fn a_crlf_file_is_written_back_as_the_text_has_it() {
        let read = content(b"a\r\nb\r\n");
        assert!(read.format.crlf);
        assert_eq!(encode(read.format, "a\r\nb\r\nc\n"), b"a\r\nb\r\nc\n");
    }

    #[test]
    fn utf16_opens_as_text_and_saves_as_utf16() {
        let read = content(b"\xFF\xFEa\0\n\0");
        assert_eq!(read.text, "a\n");
        assert_eq!(read.format.encoding, Encoding::Utf16Le);
        assert_eq!(read.read_only, None);
        assert_eq!(encode(read.format, "b"), b"\xFF\xFEb\0");
    }

    #[test]
    fn binary_and_undecodable_files_open_read_only_with_replacement_characters() {
        let binary = content(b"PK\x03\x04\0\0\xFF");
        assert_eq!(binary.read_only, Some(ReadOnly::Binary));
        assert!(binary.text.contains('\u{FFFD}'));
        let nul_in_utf8 = content(b"text\0more");
        assert_eq!(nul_in_utf8.read_only, Some(ReadOnly::Binary));
        assert_eq!(nul_in_utf8.text, "text\0more");
        let latin1 = content(b"Gr\xFC\xDFe");
        assert_eq!(latin1.read_only, Some(ReadOnly::Undecodable));
        assert_eq!(latin1.text, "Gr\u{FFFD}\u{FFFD}e");
        assert!(ReadOnly::Undecodable.is_lossy() && !ReadOnly::Protected.is_lossy());
    }

    #[test]
    fn a_chosen_encoding_opens_an_undecodable_or_seemingly_binary_file_as_text() {
        let latin1 = FileContent::decode_as(b"Gr\xFC\xDFe".to_vec(), Stamp::UNREACHABLE, None, Charset::Latin1);
        assert_eq!((latin1.text.as_str(), latin1.read_only), ("Grüße", None));
        assert_eq!(latin1.charset(), Some(Charset::Latin1));
        let wide = FileContent::decode_as(b"h\0i\0".to_vec(), Stamp::UNREACHABLE, None, Charset::Utf16Le);
        assert_eq!((wide.text.as_str(), wide.read_only), ("hi", None));
        let protected = Some(ReadOnly::Protected);
        let locked = FileContent::decode_as(b"\xFC".to_vec(), Stamp::UNREACHABLE, protected, Charset::Latin1);
        assert_eq!(locked.read_only, protected, "the encoding lifts no other reason");
        let broken = FileContent::decode_as(b"\x82".to_vec(), Stamp::UNREACHABLE, None, Charset::ShiftJis);
        assert_eq!(
            (broken.read_only, broken.charset()),
            (Some(ReadOnly::Undecodable), None)
        );
        assert_eq!(
            encode_as(FileFormat::default(), Some(Charset::Latin1), "ü"),
            Ok(vec![0xFC])
        );
    }

    #[test]
    fn reading_tells_a_protected_file_and_refuses_a_folder() {
        let dir = scratch("protected");
        let path = dir.join("locked.txt");
        fs::write(&path, "text").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        let read = FileContent::read(&path).unwrap();
        assert_eq!(read.read_only, Some(ReadOnly::Protected));
        assert_eq!(read.stamp, stamp(&path));
        assert_eq!(read.fingerprint, Fingerprint::of(b"text"));
        assert_eq!(FileContent::read(&dir).unwrap_err().kind(), io::ErrorKind::IsADirectory);
        assert_eq!(stamp(&dir.join("missing")), Stamp::UNREACHABLE);
    }

    #[test]
    fn reading_refuses_what_is_neither_a_file_nor_a_folder() {
        let device = Path::new("/dev/zero");
        assert_eq!(
            FileContent::read(device).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        let dir = scratch("special");
        let link = dir.join("zero");
        symlink(device, &link).unwrap();
        assert_eq!(FileContent::read(&link).unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(
            FileContent::read(&dir.join("missing")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }
}
