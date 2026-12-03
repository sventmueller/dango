//! The file system calls the instant stage's sources would need, counted per thread: on the main thread each one may
//! hold up a key, as a folder on a network volume can take seconds to answer, so only the delayed stage makes them.

use std::cell::Cell;
use std::path::Path;

thread_local! {
    static TOUCHES: Cell<u64> = const { Cell::new(0) };
}

/// How often this thread reached the file system for the suggestions' folders, programs and specs; the instant
/// stage leaves it as it was.
pub fn touches() -> u64 {
    TOUCHES.with(Cell::get)
}

fn touch() {
    TOUCHES.with(|touches| touches.set(touches.get() + 1));
}

pub(crate) fn read_dir(dir: &Path) -> std::io::Result<std::fs::ReadDir> {
    touch();
    std::fs::read_dir(dir)
}

/// What `path` leads to, following a symbolic link.
pub(crate) fn metadata(path: &Path) -> std::io::Result<std::fs::Metadata> {
    touch();
    std::fs::metadata(path)
}

pub(crate) fn open(path: &Path) -> std::io::Result<std::fs::File> {
    touch();
    std::fs::File::open(path)
}

/// Whether `path` is a file anyone may run, as the shell looks a program up.
pub(crate) fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}
