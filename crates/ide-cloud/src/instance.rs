//! Locally reserves a stable number for each concurrent publisher of CloudKit records.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

/// A number for a running instance, reserved until this value is dropped.
pub struct InstanceSlot {
    /// The number to reuse in record names across launches.
    pub number: u32,
    _lock: File,
}

impl InstanceSlot {
    /// Reserves the lowest free number in `dir`, which is local to the publisher's bundle.
    /// Call on a worker because opening the files may wait for the filesystem.
    pub fn reserve(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        for number in 1..=u32::MAX {
            let lock = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(dir.join(format!("instance-{number}.lock")))?;
            match lock.try_lock() {
                Ok(()) => return Ok(Self { number, _lock: lock }),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(why)) => return Err(why),
            }
        }
        Err(io::Error::other("no free companion instance numbers"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_publishers_get_distinct_numbers_and_restarts_reuse_them() {
        let dir = std::env::temp_dir().join(format!("ide-cloud-instance-{}", std::process::id()));
        let first = InstanceSlot::reserve(&dir).unwrap();
        let second = InstanceSlot::reserve(&dir).unwrap();
        assert_eq!((first.number, second.number), (1, 2));
        drop(first);
        let restarted = InstanceSlot::reserve(&dir).unwrap();
        assert_eq!(restarted.number, 1);
        drop((restarted, second));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
