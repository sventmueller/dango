//! What a terminal view does for the graphics protocols (E27): reading the files and shared memory a program names,
//! only where the session runs on this Mac (R31), and decoding image files in the sandboxed decoder (E16, E22). Every
//! refusal and failure looks the same to the program, which learns nothing about files it could not read itself.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use objc2::DefinedClass;
use term_session::graphics::{Loader, Medium, Pixels};

use crate::view::TerminalView;

/// The most bytes read from a file or shared memory object.
const MOST_BYTES: u64 = 64 << 20;
/// The longest side a decoded image keeps; larger ones are scaled down.
const MOST_SIDE: u32 = 4096;
/// What a temporary file's path must hold before the terminal deletes it, as kitty's protocol asks.
const TEMPORARY_MARK: &str = "tty-graphics-protocol";

impl TerminalView {
    /// Marks the session as one that runs elsewhere, whose programs may not name this Mac's files; before `spawn`.
    pub fn set_remote(&self) {
        self.ivars().remote.set(true);
    }

    /// The loader for the view's session, which reads files only where the session runs on this Mac.
    pub(crate) fn graphics_loader(&self) -> std::sync::Arc<ViewLoader> {
        let ssh = matches!(
            self.ivars().program.borrow().as_ref(),
            Some(term_session::Program::Ssh(_))
        );
        std::sync::Arc::new(ViewLoader {
            local: !self.ivars().remote.get() && !ssh,
            font: self.fonts().regular_name(),
        })
    }
}

/// The loader of a view's session.
pub(crate) struct ViewLoader {
    /// The session runs on this Mac, so a program may name its files.
    pub(crate) local: bool,
    /// The PostScript name of the terminal's regular face, for the Glyph Protocol's query.
    pub(crate) font: String,
}

impl Loader for ViewLoader {
    fn read(&self, medium: Medium, name: &str, offset: u64, size: u64) -> Option<Vec<u8>> {
        if !self.local {
            return None;
        }
        let read = match medium {
            Medium::File => regular_file(name).and_then(|path| read_file(&path, offset, size)),
            Medium::TemporaryFile => {
                let path = regular_file(name).filter(|path| temporary(path))?;
                let bytes = read_file(&path, offset, size);
                let _ = std::fs::remove_file(&path);
                bytes
            }
            Medium::SharedMemory => shared_memory(name, offset, size),
            // The session turns an asset into a file of the program's directory before it gets here.
            Medium::Asset => None,
        };
        if read.is_none() {
            term_base::diag::report("a program's image file", "could not or may not be read");
        }
        read
    }

    /// PNG, JPEG, GIF, WebP and BMP in the decoder's own code, else whatever macOS reads (TIFF, PDF, HEIC …), as
    /// iTerm2 shows any of them; both in the sandboxed decoder.
    fn decode(&self, bytes: &[u8]) -> Option<Pixels> {
        let decoded =
            splat_decoder::decode(bytes, MOST_SIDE).or_else(|| splat_decoder::decode_native(bytes, MOST_SIDE));
        match decoded? {
            splat_decoder::Decoded::Rgba {
                width, height, pixels, ..
            } => Pixels::new(width, height, pixels),
            _ => None,
        }
    }

    fn covers(&self, c: char) -> Option<bool> {
        Some(term_render::render::covers(&self.font, c))
    }
}

/// `name` as a regular file to read: an absolute path outside the system's device and process folders, checked
/// before anything opens it, as opening a special file may already do something.
fn regular_file(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if !path.is_absolute() {
        return None;
    }
    let real = std::fs::canonicalize(path).ok()?;
    let sensitive = ["/dev", "/proc", "/sys", "/private/var/run"];
    if sensitive.iter().any(|folder| real.starts_with(folder)) {
        return None;
    }
    std::fs::metadata(&real).ok()?.is_file().then_some(real)
}

/// Whether `path` lies in a temporary folder and says it was written for the graphics protocol.
fn temporary(path: &Path) -> bool {
    let mut folders = vec![
        PathBuf::from("/tmp"),
        PathBuf::from("/private/tmp"),
        PathBuf::from("/private/var/folders"),
    ];
    if let Some(own) = std::env::var_os("TMPDIR").and_then(|dir| std::fs::canonicalize(dir).ok()) {
        folders.push(own);
    }
    folders.iter().any(|folder| path.starts_with(folder)) && path.to_string_lossy().contains(TEMPORARY_MARK)
}

/// At most `size` bytes of `path` from `offset`, all to its end for 0; a size past the end reads to the end, as
/// kitty does, whose `kitten icat` sends the length of the path as the size when it probes.
fn read_file(path: &Path, offset: u64, size: u64) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(offset)).ok()?;
    let wanted = if size == 0 { MOST_BYTES } else { size.min(MOST_BYTES) };
    let mut bytes = Vec::new();
    file.take(wanted).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The bytes of the POSIX shared memory object `name`, which is unlinked once read, as the protocol asks.
fn shared_memory(name: &str, offset: u64, size: u64) -> Option<Vec<u8>> {
    let name = std::ffi::CString::new(name).ok()?;
    // SAFETY: `name` is a valid C string; the descriptor is closed below on every path.
    let descriptor = unsafe { libc::shm_open(name.as_ptr(), libc::O_RDONLY) };
    if descriptor < 0 {
        return None;
    }
    // SAFETY: The descriptor was just opened and is owned by nothing else, so the file closes it when dropped.
    let file = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(descriptor) };
    // SAFETY: `name` is a valid C string; the object is gone for others once read, as the protocol says.
    unsafe { libc::shm_unlink(name.as_ptr()) };
    let length = file.metadata().ok()?.len();
    let rest = length.checked_sub(offset)?;
    let wanted = if size == 0 { rest } else { size.min(rest) };
    if wanted > MOST_BYTES {
        return None;
    }
    let length = usize::try_from(length).ok()?;
    // SAFETY: A read-only mapping of the whole object, shared as macOS maps shared memory no other way, unmapped
    // before returning; its length is the file's.
    let mapped = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            length,
            libc::PROT_READ,
            libc::MAP_SHARED,
            std::os::fd::AsRawFd::as_raw_fd(&file),
            0,
        )
    };
    if mapped == libc::MAP_FAILED {
        return None;
    }
    let (start, end) = (usize::try_from(offset).ok()?, usize::try_from(offset + wanted).ok()?);
    // SAFETY: The mapping holds `length` readable bytes and `start..end` lies within them, as checked above.
    let bytes = unsafe { std::slice::from_raw_parts(mapped.cast::<u8>(), length)[start..end].to_vec() };
    // SAFETY: The mapping made above, of that length, which nothing else uses.
    unsafe { libc::munmap(mapped, length) };
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_regular_files_outside_device_folders_are_read_and_temporary_ones_go_once_read() {
        let loader = ViewLoader {
            local: true,
            font: String::new(),
        };
        assert!(loader.read(Medium::File, "/dev/zero", 0, 4).is_none());
        assert!(loader.read(Medium::File, "relative/path", 0, 0).is_none());
        let dir = std::env::temp_dir().join(format!("{TEMPORARY_MARK}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("image.rgba");
        std::fs::write(&file, [1, 2, 3, 4, 5]).unwrap();
        let name = file.to_string_lossy().to_string();
        assert_eq!(loader.read(Medium::File, &name, 1, 3), Some(vec![2, 3, 4]));
        assert_eq!(
            loader.read(Medium::File, &name, 0, 9),
            Some(vec![1, 2, 3, 4, 5]),
            "to the end, not past it"
        );
        assert!(
            ViewLoader {
                local: false,
                font: String::new()
            }
            .read(Medium::File, &name, 0, 0)
            .is_none(),
            "a remote session reads none"
        );
        assert_eq!(
            loader.read(Medium::TemporaryFile, &name, 0, 0),
            Some(vec![1, 2, 3, 4, 5])
        );
        assert!(!file.exists(), "the temporary file is gone");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_output_waits_for_an_image_longer_than_one_try_of_the_decoder_may_take() {
        let loader = ViewLoader {
            local: true,
            font: String::new(),
        };
        assert!(loader.deadline() > splat_decoder::protocol::TIMEOUT);
    }
}
