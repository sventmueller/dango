//! The commands this Mac took, noted in the state and in the instance's file.

use ide_core::lane::DISK;

use crate::answer::Failed;
use crate::held::millis_now;
use crate::ran;
use crate::state::State;

/// Writes the commands taken to their file on the disk lane, when `changed`; a later write holds all an earlier one
/// would.
pub(crate) fn keep_ran(cx: &State, changed: bool) {
    let Some((file, kept)) = changed.then(|| cx.commands.ran.borrow().to_keep()).flatten() else {
        return;
    };
    let queued = DISK.try_run(move || {
        if let Err(error) = ide_core::atomic_write::write_json(&file, &kept) {
            ide_core::diag::report("keeping the commands this Mac took", &error);
        }
    });
    if queued.is_err() {
        ide_core::diag::report("keeping the commands this Mac took", "the disk lane is full");
    }
}

/// Records that command `id` of the iPhone ended with `result`.
pub(crate) fn ended(cx: &State, id: &str, result: &Result<(), Failed>) {
    let changed = cx.commands.ran.borrow_mut().end(id, result, millis_now());
    keep_ran(cx, changed);
}

/// The file that keeps the commands an instance took, with what it held when the instance was reserved.
pub(crate) struct KeptCommands(pub(crate) std::path::PathBuf, pub(crate) ran::Read);

impl KeptCommands {
    /// Those `file` keeps; blocks for the disk.
    pub(crate) fn read(file: std::path::PathBuf) -> KeptCommands {
        let read = ran::read(&file, millis_now());
        KeptCommands(file, read)
    }
}

/// The commands file of the instance numbered `slot` in `dir`, and what it holds; on the disk lane.
pub(crate) fn read_ran(dir: &std::path::Path, slot: u32) -> KeptCommands {
    KeptCommands::read(ran::file_in(dir, slot))
}
