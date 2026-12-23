//! A new file taking the place of an old one only while that still holds what the document knows of it: the two change
//! places in one step, and what came out is looked at before it goes, so that a write of another program between the
//! last look and the exchange is found and put back.

use std::fs::{self, File, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{CWD, RenameFlags, renameat_with};
use rustix::io::Errno;
use splat_file_state::{Fingerprint, Stamp};

use super::{stamp, stamp_of};

/// How often a file that comes, goes or changes under an exchange is met again before the save gives up.
const TRIES: usize = 4;

/// What a file must still hold for a save to replace it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Expected {
    pub(crate) stamp: Stamp,
    pub(crate) fingerprint: Fingerprint,
}

impl Expected {
    /// Whether the file at `path` holds it, or there is none; its date and size decide whether to read it.
    pub(super) fn holds(&self, path: &Path) -> io::Result<bool> {
        let now = stamp(path);
        if !now.is_reached() || now == self.stamp {
            return Ok(true);
        }
        Ok(Fingerprint::of(&fs::read(path)?) == self.fingerprint)
    }
}

/// Why a file was not written.
#[derive(Debug)]
pub(crate) enum WriteError {
    /// The file holds something else than expected; it stays as it is.
    Changed,
    Io(io::Error),
}

impl From<io::Error> for WriteError {
    fn from(error: io::Error) -> WriteError {
        WriteError::Io(error)
    }
}

impl From<WriteError> for io::Error {
    fn from(error: WriteError) -> io::Error {
        match error {
            WriteError::Changed => io::Error::other("the file changed on disk"),
            WriteError::Io(error) => error,
        }
    }
}

/// Why the new file did not take the old one's place.
#[derive(Debug)]
pub(super) enum PlaceError {
    /// The new file is where it was.
    Failed(WriteError),
    /// The version of another program came out and could not go back; it lies where the new file was and must stay.
    Stranded(io::Error),
}

impl From<io::Error> for PlaceError {
    fn from(error: io::Error) -> PlaceError {
        PlaceError::Failed(error.into())
    }
}

/// What happens at the moments of a write; an error ends the write there as one of the system's would.
pub(crate) type Pause<'a> = &'a dyn Fn(Moment) -> io::Result<()>;

/// The moments of a write at which the tests let another program in or the system fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moment {
    /// Half of the bytes are written.
    Half,
    /// The target was looked at for the last time.
    Checked,
    /// The new file is in place.
    Placed,
}

/// One version of one file, as far as the file system tells versions apart.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Version {
    device: u64,
    inode: u64,
    stamp: Stamp,
}

impl Version {
    fn of(meta: &Metadata) -> Version {
        Version {
            device: meta.dev(),
            inode: meta.ino(),
            stamp: stamp_of(meta),
        }
    }

    fn at(path: &Path) -> io::Result<Version> {
        fs::symlink_metadata(path).map(|meta| Version::of(&meta))
    }
}

/// Puts the finished file `new`, open as `file`, in the place of `target` if that holds what is `expected` or is
/// gone. Where the file system cannot exchange two files, `target` is looked at right before it is replaced.
pub(super) fn place(
    new: &Path,
    file: &File,
    target: &Path,
    expected: &Expected,
    pause: Pause<'_>,
) -> Result<(), PlaceError> {
    let ours = Version::of(&file.metadata()?);
    for _ in 0..TRIES {
        if is_missing(target)? {
            match renameat_with(CWD, new, CWD, target, RenameFlags::NOREPLACE) {
                Err(Errno::EXIST) => continue,
                Err(error) if is_unsupported(error) => fs::rename(new, target)?,
                placed => placed.map_err(io::Error::from)?,
            }
            return Ok(());
        }
        if !expected.holds(target)? {
            return Err(PlaceError::Failed(WriteError::Changed));
        }
        pause(Moment::Checked)?;
        match swap(new, target) {
            Ok(()) => return look_at_old(new, target, ours, expected),
            Err(Errno::NOENT) => {}
            Err(error) if is_unsupported(error) => {
                if !expected.holds(target)? {
                    return Err(PlaceError::Failed(WriteError::Changed));
                }
                return Ok(fs::rename(new, target)?);
            }
            Err(error) => return Err(io::Error::from(error).into()),
        }
    }
    Err(io::Error::from(io::ErrorKind::ResourceBusy).into())
}

fn is_missing(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn swap(one: &Path, other: &Path) -> Result<(), Errno> {
    renameat_with(CWD, one, CWD, other, RenameFlags::EXCHANGE)
}

/// Whether `error` says that the file system or the kernel knows no such way to rename.
fn is_unsupported(error: Errno) -> bool {
    [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::INVAL, Errno::NOSYS].contains(&error)
}

/// The exchange put `ours` at `target` and what was there at `old`: removes that if it is what was `expected`, and
/// else puts it back.
fn look_at_old(old: &Path, target: &Path, ours: Version, expected: &Expected) -> Result<(), PlaceError> {
    let known = fs::symlink_metadata(old).and_then(|meta| Ok(meta.is_file() && expected.holds(old)?));
    if let Ok(true) = known {
        if let Err(error) = fs::remove_file(old) {
            ide_core::diag::report("removing the old file of a save", error);
        }
        return Ok(());
    }
    put_back(old, target, ours).map_err(|error| {
        let kept = old.display();
        let why = format!("another program's version of the file is in {kept}: {error}");
        PlaceError::Stranded(io::Error::new(error.kind(), why))
    })?;
    Err(PlaceError::Failed(
        known.map_or_else(WriteError::Io, |_| WriteError::Changed),
    ))
}

/// Puts the version at `old` back to `target`, where `ours` took its place. A version that replaced `ours` there
/// meanwhile is newer than the one at `old` and stays instead.
fn put_back(old: &Path, target: &Path, ours: Version) -> io::Result<()> {
    let mut placed = ours;
    for _ in 0..TRIES {
        let returning = Version::at(old)?;
        match swap(old, target) {
            Err(Errno::NOENT) => return Ok(renameat_with(CWD, old, CWD, target, RenameFlags::NOREPLACE)?),
            swapped => swapped?,
        }
        if Version::at(old)? == placed {
            return Ok(());
        }
        placed = returning;
    }
    Err(io::Error::from(io::ErrorKind::ResourceBusy))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::super::tests::scratch;
    use super::*;

    /// The new file, its open descriptor and the old file, which holds `held`.
    fn files(dir: &Path, held: &str) -> (PathBuf, File, PathBuf) {
        let (new, target) = (dir.join(".a.tmp"), dir.join("a.txt"));
        fs::write(&new, "ours").unwrap();
        fs::write(&target, held).unwrap();
        let file = File::open(&new).unwrap();
        (new, file, target)
    }

    fn expected(path: &Path) -> Expected {
        Expected {
            stamp: stamp(path),
            fingerprint: Fingerprint::of(&fs::read(path).unwrap()),
        }
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn the_new_file_takes_the_place_of_the_expected_one_and_the_old_one_goes() {
        let dir = scratch("exchange");
        let (new, file, target) = files(&dir, "base");
        place(&new, &file, &target, &expected(&target), &|_| Ok(())).unwrap();
        assert_eq!(read(&target), "ours");
        assert!(!new.exists());
    }

    #[test]
    fn a_version_written_after_the_last_look_goes_back() {
        let dir = scratch("exchange-late");
        for in_place in [true, false] {
            let (new, file, target) = files(&dir, "base");
            let known = expected(&target);
            let foreign = |moment| {
                if moment == Moment::Checked && in_place {
                    fs::write(&target, "from another program").unwrap();
                } else if moment == Moment::Checked {
                    let other = dir.join("other");
                    fs::write(&other, "from another program").unwrap();
                    fs::rename(&other, &target).unwrap();
                }
                Ok(())
            };
            let refused = place(&new, &file, &target, &known, &foreign);
            assert!(
                matches!(refused, Err(PlaceError::Failed(WriteError::Changed))),
                "{refused:?}"
            );
            assert_eq!(read(&target), "from another program");
            assert_eq!(
                read(&new),
                "ours",
                "the save's own file is back for its caller to remove"
            );
        }
    }

    #[test]
    fn a_link_put_in_the_targets_place_goes_back_though_it_leads_to_the_expected_text() {
        let dir = scratch("exchange-link");
        let (new, file, target) = files(&dir, "base");
        let known = expected(&target);
        let moved = dir.join("moved.txt");
        let link = |moment| {
            if moment == Moment::Checked {
                fs::rename(&target, &moved).unwrap();
                symlink("moved.txt", &target).unwrap();
            }
            Ok(())
        };
        assert!(place(&new, &file, &target, &known, &link).is_err());
        assert!(fs::symlink_metadata(&target).unwrap().is_symlink());
        assert_eq!(read(&moved), "base");
    }

    #[test]
    fn a_target_that_comes_or_goes_meanwhile_is_met_as_it_is() {
        let dir = scratch("exchange-gone");
        let (new, file, target) = files(&dir, "base");
        let known = expected(&target);
        place(&new, &file, &target, &known, &|_| fs::remove_file(&target)).unwrap();
        assert_eq!(read(&target), "ours", "a file removed meanwhile is written anew");

        let (new, file, target) = files(&dir, "somebody else's");
        let refused = place(&new, &file, &target, &known, &|_| Ok(()));
        assert!(matches!(refused, Err(PlaceError::Failed(WriteError::Changed))));
    }

    #[test]
    fn of_two_versions_written_around_the_exchange_the_newer_one_stays() {
        let dir = scratch("exchange-twice");
        let (old, file, target) = files(&dir, "first");
        let ours = Version::of(&file.metadata().unwrap());
        swap(&old, &target).unwrap();
        fs::write(dir.join("second"), "second").unwrap();
        fs::rename(dir.join("second"), &target).unwrap();
        put_back(&old, &target, ours).unwrap();
        assert_eq!(read(&target), "second");

        let (old, file, target) = files(&dir, "first");
        let ours = Version::of(&file.metadata().unwrap());
        swap(&old, &target).unwrap();
        fs::remove_file(&target).unwrap();
        put_back(&old, &target, ours).unwrap();
        assert_eq!(read(&target), "first");
        assert!(!old.exists());
    }
}
