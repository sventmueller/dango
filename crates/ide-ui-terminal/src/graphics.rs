//! What a terminal view does for the graphics protocols (E27): reading the files and shared memory a program names,
//! only where the session runs on this Mac (R31), and decoding image files in the sandboxed decoder (E16, E22). Every
//! refusal and failure looks the same to the program, which learns nothing about files it could not read itself.

use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use ide_terminal::graphics::{Loader, Medium, Pixels};
use objc2::DefinedClass;

use crate::held::process::Process;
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
        self.ivars().process.set_remote();
    }
}

impl Process {
    /// The loader for the view's session, which reads files only where the session runs on this Mac.
    pub(crate) fn graphics_loader(&self, view: &TerminalView) -> std::sync::Arc<ViewLoader> {
        std::sync::Arc::new(ViewLoader {
            local: !self.is_remote() && !self.runs_ssh(),
            font: view.ivars().appearance.fonts(view).regular_name(),
        })
    }
}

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
            Medium::File => regular_file(name).and_then(|(_, file)| read_file(file, offset, size)),
            Medium::TemporaryFile => temporary_file(name, offset, size),
            Medium::SharedMemory => shared_memory(name, offset, size),
            // The session turns an asset into a file of the program's directory before it gets here.
            Medium::Asset => return None,
        };
        read.inspect_err(|error| ide_core::diag::report("a program's image file", error))
            .ok()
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
        Some(ide_ui_terminal_render::render::covers(&self.font, c))
    }
}

/// `name` opened as a regular file to read, with its real path: an absolute path outside the system's device and
/// process folders, opened without waiting and without following a link swapped in since, and judged by what was
/// opened, as opening a special file may already do something.
fn regular_file(name: &str) -> Result<(PathBuf, std::fs::File)> {
    ide_core::main_guard::blocking("opening a program's image file");
    use std::os::unix::fs::OpenOptionsExt;
    let path = Path::new(name);
    if !path.is_absolute() {
        return Err(refused("the path is not absolute"));
    }
    let real = std::fs::canonicalize(path)?;
    let sensitive = ["/dev", "/proc", "/sys", "/private/var/run"];
    if sensitive.iter().any(|folder| real.starts_with(folder)) {
        return Err(refused("the file lies in a folder of the system"));
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(&real)?;
    if !file.metadata()?.is_file() {
        return Err(refused("not a regular file"));
    }
    Ok((real, file))
}

fn refused(why: &str) -> Error {
    Error::new(ErrorKind::PermissionDenied, why)
}

/// What [`read_file`] reads of the temporary file `name`, which goes once it was read, as kitty's protocol asks.
fn temporary_file(name: &str, offset: u64, size: u64) -> Result<Vec<u8>> {
    let (path, file) = regular_file(name)?;
    if !temporary(&path) {
        return Err(refused("not a temporary file of the graphics protocol"));
    }
    let bytes = read_file(file, offset, size);
    if let Err(error) = std::fs::remove_file(&path) {
        ide_core::diag::report("removing a program's temporary image file", error);
    }
    bytes
}

/// Whether `path` lies in a temporary folder and says it was written for the graphics protocol.
fn temporary(path: &Path) -> bool {
    ide_core::main_guard::blocking("looking where a program's image file lies");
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

/// Bytes `start..end` from `base`, which another program may still write, so they are read with volatile reads and
/// never seen as a slice; whole words where aligned, since 64 MiB byte by byte takes tens of milliseconds.
///
/// # Safety
/// `base..base + end` must be readable for the whole call.
unsafe fn copy_volatile(base: *const u8, start: usize, end: usize) -> Vec<u8> {
    const WORD: usize = std::mem::size_of::<u64>();
    let mut bytes = Vec::with_capacity(end.saturating_sub(start));
    let mut at = start;
    while at < end && !(base.addr() + at).is_multiple_of(WORD) {
        // SAFETY: `at` lies within `start..end`, which the caller vouches for.
        bytes.push(unsafe { base.add(at).read_volatile() });
        at += 1;
    }
    while at + WORD <= end {
        // SAFETY: `at..at + WORD` lies within `start..end` and is aligned to a word, as the loop above made it.
        let word = unsafe { base.add(at).cast::<u64>().read_volatile() };
        bytes.extend_from_slice(&word.to_ne_bytes());
        at += WORD;
    }
    while at < end {
        // SAFETY: `at` lies within `start..end`, which the caller vouches for.
        bytes.push(unsafe { base.add(at).read_volatile() });
        at += 1;
    }
    bytes
}

/// At most `size` bytes of `path` from `offset`, all to its end for 0; a size past the end reads to the end, as
/// kitty does, whose `kitten icat` sends the length of the path as the size when it probes.
fn read_file(mut file: std::fs::File, offset: u64, size: u64) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let wanted = if size == 0 { MOST_BYTES } else { size.min(MOST_BYTES) };
    let mut bytes = Vec::new();
    file.take(wanted).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The bytes of the POSIX shared memory object `name`, which is unlinked once read, as the protocol asks.
fn shared_memory(name: &str, offset: u64, size: u64) -> Result<Vec<u8>> {
    ide_core::main_guard::blocking("reading a program's shared memory");
    let name = std::ffi::CString::new(name)?;
    // SAFETY: `name` is a valid C string; the descriptor is closed below on every path.
    let descriptor = unsafe { libc::shm_open(name.as_ptr(), libc::O_RDONLY) };
    if descriptor < 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: The descriptor was just opened and is owned by nothing else, so the file closes it when dropped.
    let file = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(descriptor) };
    // SAFETY: `name` is a valid C string; the object is gone for others once read, as the protocol says.
    unsafe { libc::shm_unlink(name.as_ptr()) };
    let length = file.metadata()?.len();
    let past_the_end = || Error::new(ErrorKind::InvalidInput, "the offset lies past the end");
    let rest = length.checked_sub(offset).ok_or_else(past_the_end)?;
    let wanted = if size == 0 { rest } else { size.min(rest) };
    if wanted > MOST_BYTES {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let too_large = |_| Error::from(ErrorKind::FileTooLarge);
    let length = usize::try_from(length).map_err(too_large)?;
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
        return Err(Error::last_os_error());
    }
    let start = usize::try_from(offset).map_err(too_large)?;
    let end = usize::try_from(offset + wanted).map_err(too_large)?;
    // SAFETY: The mapping holds `length` readable bytes and `start..end` lies within them, as checked above.
    let bytes = unsafe { copy_volatile(mapped.cast::<u8>().cast_const(), start, end) };
    // SAFETY: The mapping made above, of that length, which nothing else uses.
    unsafe { libc::munmap(mapped, length) };
    Ok(bytes)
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
    fn a_volatile_copy_matches_the_bytes_at_any_alignment() {
        let source: Vec<u8> = (0..100u8).collect();
        for start in 0..9 {
            for end in start..source.len() {
                // SAFETY: `source` is readable for its whole length.
                let copied = unsafe { super::copy_volatile(source.as_ptr(), start, end) };
                assert_eq!(copied, source[start..end]);
            }
        }
    }

    #[test]
    fn a_named_pipe_is_refused_without_waiting_for_a_writer() {
        let loader = ViewLoader {
            local: true,
            font: String::new(),
        };
        let dir = std::env::temp_dir().join(format!("graphics-pipe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pipe = dir.join("pipe");
        let name = std::ffi::CString::new(pipe.to_string_lossy().as_bytes()).unwrap();
        // SAFETY: `name` is a valid C string.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(loader.read(Medium::File, &pipe.to_string_lossy(), 0, 0).is_none());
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
