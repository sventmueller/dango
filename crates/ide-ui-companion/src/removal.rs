//! The removals of this Mac's records that are still owed, noted on the disk so that a quit does not lose them. Each note
//! belongs to the instance number of its record, and only whoever holds the number removes the record.

use std::io;
use std::path::{Path, PathBuf};

use ide_cloud::InstanceSlot;
use ide_core::lane::DISK;
use ide_core::main_thread::main_after;

use crate::back::{on_main, state};
use crate::state::State;
use crate::upload::RETRY;

const NOTE: &str = "removal-";

/// The file in the companion's folder `dir` that notes that the record of instance `number` is to go.
pub(crate) fn file_in(dir: &Path, number: u32) -> PathBuf {
    dir.join(format!("{NOTE}{number}"))
}

/// The instances whose records are still to go, as `dir` notes; blocks for the disk.
pub(crate) fn owed(dir: &Path) -> io::Result<Vec<u32>> {
    let entries = match std::fs::read_dir(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut owed = Vec::new();
    for entry in entries {
        let name = entry?.file_name();
        let number = name.to_str().and_then(|name| name.strip_prefix(NOTE)?.parse().ok());
        owed.extend(number);
    }
    Ok(owed)
}

/// Brings the file up to whether a removal is owed, once the link is open.
pub(crate) fn note(cx: &State) {
    let Some(link) = cx.link.get() else { return };
    let owed = cx.upload.borrow().is_removal_wanted();
    if cx.noted_removal.replace(Some(owed)) == Some(owed) {
        return;
    }
    let (file, record) = (link.removal.clone(), link.record.clone());
    let queued = DISK.try_run(move || {
        let written = if owed {
            ide_core::atomic_write::write(&file, record.as_bytes())
        } else {
            ide_core::atomic_write::remove(&file)
        };
        if let Err(error) = written {
            ide_core::diag::report("noting that this Mac is to go off the iPhone", error);
            on_main(not_noted);
        }
    });
    if queued.is_err() {
        ide_core::diag::report("noting that this Mac is to go off the iPhone", "the disk lane is full");
        not_noted(cx);
    }
}

/// The disk took no note, so it is written again after a pause.
fn not_noted(cx: &State) {
    cx.noted_removal.set(None);
    main_after(RETRY, || note(&state()));
}

/// The record of an instance that no longer runs and still owed its removal.
pub(crate) struct Stray {
    record: String,
    file: PathBuf,
    /// Keeps a new publisher from writing the record while it goes.
    _slot: InstanceSlot,
}

impl Stray {
    /// The `record` of instance `number` noted in `dir`, unless a publisher that runs has the number.
    pub(crate) fn claim(dir: &Path, number: u32, record: String) -> Option<Stray> {
        match InstanceSlot::take(dir, number) {
            Ok(slot) => Some(Stray {
                record,
                file: file_in(dir, number),
                _slot: slot?,
            }),
            Err(why) => {
                ide_core::diag::report("reserving the number of an earlier iPhone companion instance", why);
                None
            }
        }
    }
}

/// Takes the record of `stray` off the iPhone, again after a pause until it is gone.
pub(crate) fn remove_stray(cx: &State, stray: Stray) {
    let Some(link) = cx.link.get() else { return };
    let record = stray.record.clone();
    link.cloud.delete(&record, move |done| match done {
        Ok(()) => {
            let queued = DISK.try_run(move || {
                if let Err(error) = ide_core::atomic_write::remove(&stray.file) {
                    ide_core::diag::report("noting that an earlier instance is off the iPhone", error);
                }
                drop(stray);
            });
            if queued.is_err() {
                ide_core::diag::report(
                    "noting that an earlier instance is off the iPhone",
                    "the disk lane is full",
                );
            }
        }
        Err(why) => {
            ide_core::diag::report("taking an earlier instance off the iPhone", why.to_string());
            on_main(move |_| main_after(RETRY, move || remove_stray(&state(), stray)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_of_a_folder_name_the_instances_whose_records_are_to_go() {
        let dir = ide_core::testing::scratch("companion-removals");
        assert!(owed(&dir.join("missing")).unwrap().is_empty());
        for name in ["removal-2", "removal-x", "instance-3.lock"] {
            std::fs::write(dir.join(name), "mac").unwrap();
        }
        assert_eq!(owed(&dir).unwrap(), [2]);
    }

    #[test]
    fn a_record_whose_number_a_publisher_has_is_left_to_it() {
        let dir = ide_core::testing::scratch("companion-stray");
        let runs = InstanceSlot::take(&dir, 1).unwrap();
        assert!(Stray::claim(&dir, 1, "mac-1".into()).is_none());
        drop(runs);
        let stray = Stray::claim(&dir, 1, "mac-1".into()).unwrap();
        assert!(
            InstanceSlot::take(&dir, 1).unwrap().is_none(),
            "kept while the record goes"
        );
        assert_eq!(stray.file, file_in(&dir, 1));
    }
}
