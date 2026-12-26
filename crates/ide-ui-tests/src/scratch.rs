//! The folder on this Mac for the files of one test run, such as the events its reporter writes.

use std::path::PathBuf;

use ide_core::lane::DISK;

/// Removes its folder with everything in it once dropped.
#[derive(Debug)]
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(folder: PathBuf) -> Scratch {
        Scratch(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let folder = std::mem::take(&mut self.0);
        let removal = move || match std::fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                ide_core::diag::report("removing the files of a test run", error);
            }
            _ => {}
        };
        if let Err(refused) = DISK.try_run(removal) {
            ide_core::diag::report("removing the files of a test run", format!("{refused:?}"));
        }
    }
}
