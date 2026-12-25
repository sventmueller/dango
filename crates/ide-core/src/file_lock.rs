//! A lock that keeps threads and processes apart by a file: the system frees it when the process that holds it ends,
//! however it ends, so none is ever left behind.

use std::fs::{File, TryLockError};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

/// How often a wait looks again.
const POLL: Duration = Duration::from_millis(50);

/// Takes the lock at `path`, creating its folder and the file, and waits at most `wait` for whoever holds it, after which
/// the error is of kind `TimedOut`. It is held until the file is dropped. Not for the main thread.
pub fn take(path: &Path, wait: Duration) -> io::Result<File> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(POLL),
            Err(TryLockError::WouldBlock) => return Err(io::ErrorKind::TimedOut.into()),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_is_held_until_it_is_dropped() {
        let dir = crate::testing::scratch("file-lock");
        let path = dir.join("nested/lock");
        let held = take(&path, Duration::ZERO).unwrap();
        assert_eq!(take(&path, Duration::ZERO).unwrap_err().kind(), io::ErrorKind::TimedOut);
        drop(held);
        take(&path, Duration::ZERO).unwrap();
    }
}
