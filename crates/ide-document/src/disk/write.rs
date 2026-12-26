//! Writing a file at a save: a new file takes the old one's place, or where that cannot be, the file is overwritten
//! with its old content kept aside until the new one is on the disk.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Seek, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use ide_core::stamp::Stamp;
use splat_file_state::Fingerprint;

use super::exchange::{self, Expected, Moment, Pause, PlaceError, WriteError};
use super::{read_plain, save_target};

/// Writes `bytes` as the file at `path`, whatever it holds, and returns the stamp of what was written, `None` where
/// another program wrote into the file since. The bytes go to
/// a new file beside it that then takes its place, with what the old file carries (see
/// [`ide_core::file_attributes`]) and its permissions, after which the folder is flushed, so a crash or a power loss
/// leaves the old file or the new one.
///
/// A file with further hard links or another owner, or in a folder that takes no new file, is overwritten instead,
/// since replacing it would cut the links or change the owner. Its old content is on the disk in a file of its own
/// before the first byte changes, and a write that fails puts it back. A crash or a power loss in the middle leaves
/// the file with part of the new content, and the old content whole in `.<name>.<process>-<n>.old` beside it, or in
/// the user's temporary folder where the file's own takes no new file.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> io::Result<Option<Stamp>> {
    Ok(write_with(path, bytes, None, &|_| Ok(()))?)
}

/// [`write`], but only while the file still holds what is `expected` or is gone, which is looked at once more right
/// before the new one takes its place.
pub(crate) fn write_over(path: &Path, bytes: &[u8], expected: &Expected) -> Result<Option<Stamp>, WriteError> {
    write_with(path, bytes, Some(expected), &|_| Ok(()))
}

/// [`write_over`] where something is `expected` and else [`write`], telling `pause` of each moment.
pub(crate) fn write_with(
    path: &Path,
    bytes: &[u8],
    expected: Option<&Expected>,
    pause: Pause<'_>,
) -> Result<Option<Stamp>, WriteError> {
    let target = save_target(path)?;
    if let Some(expected) = expected
        && !expected.holds(&target)?
    {
        return Err(WriteError::Changed);
    }
    let existing = match fs::metadata(&target) {
        Ok(meta) => Some(meta),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if existing.as_ref().is_some_and(|meta| !meta.is_file() && !meta.is_dir()) {
        return Err(io::Error::from(io::ErrorKind::Unsupported).into());
    }
    if existing.as_ref().is_some_and(|meta| meta.nlink() > 1) {
        return overwrite(&target, bytes, expected, pause);
    }
    let folder = target.parent().unwrap_or(Path::new("/"));
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let (temporary, mut file) = match create(folder, &name, "tmp", 0o666) {
        Ok(created) => created,
        Err(error) if existing.is_some() && error.kind() == io::ErrorKind::PermissionDenied => {
            return overwrite(&target, bytes, expected, pause);
        }
        Err(error) => return Err(error.into()),
    };
    let written = match fill(&mut file, &target, existing.as_ref(), bytes, pause) {
        Ok(Some(written)) => written,
        Ok(None) => {
            discard(&temporary, &file, folder);
            return overwrite(&target, bytes, expected, pause);
        }
        Err(error) => {
            discard(&temporary, &file, folder);
            return Err(error.into());
        }
    };
    let placed = match expected {
        Some(expected) => exchange::place(&temporary, &file, &target, expected, pause),
        None => fs::rename(&temporary, &target).map_err(PlaceError::from),
    };
    match placed {
        Ok(()) => {
            let stamp = stamp_in_place(&file, &written);
            flush(folder);
            pause(Moment::Placed)?;
            Ok(stamp)
        }
        Err(PlaceError::Failed(error)) => {
            discard(&temporary, &file, folder);
            Err(error)
        }
        Err(PlaceError::Stranded(error)) => Err(error.into()),
    }
}

/// Writes `bytes` into the new `file`, which is to take the place of `target`, known as `existing` if there is one,
/// and hands it to the disk; its stamp, or `None` where it cannot have the same owner and
/// group.
fn fill(
    file: &mut File,
    target: &Path,
    existing: Option<&Metadata>,
    bytes: &[u8],
    pause: Pause<'_>,
) -> io::Result<Option<Stamp>> {
    if let Some(meta) = existing
        && !take_after(target, meta, file)?
    {
        return Ok(None);
    }
    put(file, bytes, pause)?;
    if bytes.is_empty() {
        // No write set the time, which would still be the old file's.
        file.set_modified(SystemTime::now())?;
    }
    file.sync_all()?;
    Ok(Some(Stamp::from(&file.metadata()?)))
}

/// The stamp of `file` now that it has its name, which a rename changes; `None`, so that the next look reads it, where
/// another program wrote into it since it was `written`.
fn stamp_in_place(file: &File, written: &Stamp) -> Option<Stamp> {
    let meta = (file.metadata()).inspect_err(|error| ide_core::diag::report("looking at a saved file", error));
    let now = Stamp::from(&meta.ok()?);
    now.is_same_write(written).then_some(now)
}

/// Gives the new `file` the group, the permissions and what else the file `target`, known as `meta`, carries; false
/// where it cannot have the same owner and group.
fn take_after(target: &Path, meta: &Metadata, file: &File) -> io::Result<bool> {
    let own = file.metadata()?;
    if own.uid() != meta.uid() {
        return Ok(false);
    }
    if own.gid() != meta.gid() && std::os::unix::fs::fchown(file, None, Some(meta.gid())).is_err() {
        return Ok(false);
    }
    // A file its owner may write but not read keeps its content to itself, and so what it carries.
    match File::open(target) {
        Ok(old) => {
            // Nothing a file carries beside its content is worth a failed save.
            if let Err(error) = ide_core::file_attributes::copy(&old, file) {
                ide_core::diag::report("keeping a saved file's attributes", error);
            }
            // A file taken out of a remote workspace's copy keeps that mark, but what is saved here is this Mac's own.
            ide_mirror::copy_mark::clear(file);
        }
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
        Err(error) => ide_core::diag::report("keeping a saved file's attributes", error),
    }
    file.set_permissions(fs::Permissions::from_mode(meta.permissions().mode() & 0o7777))?;
    Ok(true)
}

/// What is reported when a file of a failed save stays behind.
const DISCARDING: &str = "removing the file of a failed save";

/// Removes the new file `temporary`, also where the access control list it took over forbids that.
fn discard(temporary: &Path, file: &File, folder: &Path) {
    match fs::remove_file(temporary) {
        Ok(()) => return,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
        Err(error) => return ide_core::diag::report(DISCARDING, error),
    }
    let removed = create(folder, "plain", "tmp", 0o600).and_then(|(path, plain)| {
        let released = ide_core::file_attributes::copy_access(&plain, file);
        fs::remove_file(path)?;
        released?;
        fs::remove_file(temporary)
    });
    if let Err(error) = removed {
        ide_core::diag::report(DISCARDING, error);
    }
}

/// Hands the names in `folder` to the disk; some file systems refuse that, and the files have their content anyway.
fn flush(folder: &Path) {
    let _ = File::open(folder).and_then(|folder| folder.sync_all());
}

fn overwrite(
    target: &Path,
    bytes: &[u8],
    expected: Option<&Expected>,
    pause: Pause<'_>,
) -> Result<Option<Stamp>, WriteError> {
    overwrite_with(target, bytes, expected, |file| put(file, bytes, pause))
}

fn put(file: &mut File, bytes: &[u8], pause: Pause<'_>) -> io::Result<()> {
    let (first, rest) = bytes.split_at(bytes.len() / 2);
    file.write_all(first)?;
    pause(Moment::Half)?;
    file.write_all(rest)
}

/// Overwrites the file `target` with `bytes`, which `put` writes, unless it holds something else than `expected`.
fn overwrite_with(
    target: &Path,
    bytes: &[u8],
    expected: Option<&Expected>,
    put: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<Option<Stamp>, WriteError> {
    let mut file = OpenOptions::new().write(true).open(target)?;
    let before = Stamp::from(&file.metadata()?);
    let kept = keep_aside(target)?;
    let unchanged = expected.map_or(Ok(true), |expected| is_kept(&file, target, before, &kept, expected));
    if !matches!(unchanged, Ok(true)) {
        let _ = fs::remove_file(&kept);
        return Err(unchanged.map_or_else(WriteError::Io, |_| WriteError::Changed));
    }
    let length = bytes.len() as u64;
    let written = (|| {
        reserve(&file, length)?;
        put(&mut file)?;
        file.set_len(length)?;
        if bytes.is_empty() {
            file.set_modified(SystemTime::now())?;
        }
        file.sync_all()?;
        file.metadata()
    })();
    match written {
        Ok(meta) => {
            let _ = fs::remove_file(&kept);
            Ok(stamp_if_held(target, &meta, bytes))
        }
        Err(error) => match put_back(&kept, &mut file) {
            Ok(()) => {
                let _ = fs::remove_file(&kept);
                Err(error.into())
            }
            Err(lost) => {
                let kept = kept.display();
                let why = format!("{error}; putting the old content back failed too ({lost}), it is in {kept}");
                Err(io::Error::new(error.kind(), why).into())
            }
        },
    }
}

/// Whether `file`, open for overwriting, is still the one at `target` and holds what is `expected`: under the stamp
/// expected, or as `kept` was copied from it since it had the stamp `before`.
fn is_kept(file: &File, target: &Path, before: Stamp, kept: &Path, expected: &Expected) -> io::Result<bool> {
    let (own, there) = (file.metadata()?, fs::metadata(target)?);
    if (own.dev(), own.ino()) != (there.dev(), there.ino()) {
        return Ok(false);
    }
    let now = Stamp::from(&own);
    Ok(expected.stamp == Some(now) || now == before && Fingerprint::of(&fs::read(kept)?) == expected.fingerprint)
}

/// The stamp of the overwritten file `target`, `meta` once it was written, if it holds `bytes`; else `None`, so
/// that the next look reads what another program wrote into it meanwhile. A file that may be written but not read is
/// taken to hold them.
fn stamp_if_held(target: &Path, meta: &Metadata, bytes: &[u8]) -> Option<Stamp> {
    let held = match read_plain(target) {
        Ok(held) => held.as_deref() == Some(bytes),
        Err(error) => error.kind() == io::ErrorKind::PermissionDenied,
    };
    held.then(|| Stamp::from(meta))
}

/// Copies the content of the file `target` into a new file only its user may read and hands it to the disk: beside
/// `target`, or in the user's temporary folder where that takes no new file.
fn keep_aside(target: &Path) -> io::Result<PathBuf> {
    let mut old = File::open(target)?;
    let folder = target.parent().unwrap_or(Path::new("/"));
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let elsewhere = std::env::temp_dir();
    let (folder, (path, mut copy)) = match create(folder, &name, "old", 0o600) {
        Ok(created) => (folder, created),
        Err(_) => (elsewhere.as_path(), create(&elsewhere, &name, "old", 0o600)?),
    };
    match io::copy(&mut old, &mut copy).and_then(|_| copy.sync_all()) {
        Ok(()) => {
            flush(folder);
            Ok(path)
        }
        Err(error) => {
            let _ = fs::remove_file(&path);
            Err(error)
        }
    }
}

/// Makes sure `file` has room for `length` bytes, so that a full disk shows before its content changes; where the
/// file system reserves nothing, the write itself shows it.
fn reserve(file: &File, length: u64) -> io::Result<()> {
    if length <= file.metadata()?.len() {
        return Ok(());
    }
    match rustix::fs::fallocate(file, rustix::fs::FallocateFlags::empty(), 0, length) {
        Err(error @ (rustix::io::Errno::NOSPC | rustix::io::Errno::DQUOT)) => Err(error.into()),
        _ => Ok(()),
    }
}

fn put_back(kept: &Path, file: &mut File) -> io::Result<()> {
    let mut kept = File::open(kept)?;
    file.rewind()?;
    let length = io::copy(&mut kept, file)?;
    file.set_len(length)?;
    file.sync_all()
}

/// Makes a hidden file of its own in `folder` for the file `name`, with `mode` as far as the user's mask lets it.
fn create(folder: &Path, name: &str, extension: &str, mode: u32) -> io::Result<(PathBuf, File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    loop {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(ide_core::atomic_write::scratch_name(
            name,
            &format!("{}-{n}.{extension}", std::process::id()),
        ));
        match OpenOptions::new().write(true).create_new(true).mode(mode).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::super::FileKey;
    use super::super::tests::scratch;
    use super::*;

    fn names(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).unwrap();
        entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_save_replaces_the_file_and_keeps_its_permissions() {
        let dir = scratch("permissions");
        let path = dir.join("script.sh");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o751)).unwrap();
        let before = FileKey::of(&path).unwrap();
        let stamped = write(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o7777, 0o751);
        assert_ne!(
            FileKey::of(&path).unwrap(),
            before,
            "a new file took the old one's place"
        );
        assert_eq!(stamped, Stamp::of(&path));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file stays behind");
    }

    #[test]
    fn a_file_with_the_longest_name_is_replaced_and_overwritten() {
        let dir = scratch("long-name");
        for name in ["a".repeat(255), "ü".repeat(127), "😀".repeat(63)] {
            let path = dir.join(&name);
            fs::write(&path, "old").unwrap();
            write(&path, b"new").unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"new");
            overwrite(&path, b"newer", None, &|_| Ok(())).unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"newer");
            assert_eq!(names(&dir), [name]);
            fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn a_save_into_a_folder_that_cannot_be_flushed_still_replaces_the_file() {
        let dir = scratch("unflushable");
        let folder = dir.join("write-only");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("file.txt");
        fs::write(&path, "old").unwrap();
        let before = FileKey::of(&path).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o300)).unwrap();
        let written = write(&path, b"new");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        written.unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_ne!(
            FileKey::of(&path).unwrap(),
            before,
            "a new file took the old one's place"
        );
        assert_eq!(
            fs::read_dir(&folder).unwrap().count(),
            1,
            "no temporary file stays behind"
        );
    }

    #[test]
    fn a_save_through_a_symbolic_link_writes_its_target_and_keeps_the_link() {
        let dir = scratch("symlink");
        fs::create_dir(dir.join("real")).unwrap();
        let target = dir.join("real/file.txt");
        fs::write(&target, "old").unwrap();
        let link = dir.join("link.txt");
        symlink("real/file.txt", &link).unwrap();
        write(&link, b"new").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(FileKey::of(&link).unwrap(), FileKey::of(&target).unwrap());

        let dangling = dir.join("dangling.txt");
        symlink("real/new.txt", &dangling).unwrap();
        write(&dangling, b"born").unwrap();
        assert_eq!(fs::read(dir.join("real/new.txt")).unwrap(), b"born");
        assert!(fs::symlink_metadata(&dangling).unwrap().file_type().is_symlink());
    }

    #[test]
    fn a_file_with_another_hard_link_is_written_in_place() {
        let dir = scratch("hardlink");
        let path = dir.join("a.txt");
        fs::write(&path, "old").unwrap();
        fs::hard_link(&path, dir.join("b.txt")).unwrap();
        write(&path, b"new").unwrap();
        assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"new");
        assert_eq!(FileKey::of(&path).unwrap(), FileKey::of(&dir.join("b.txt")).unwrap());
    }

    #[test]
    fn a_save_keeps_the_spelling_of_a_name_on_a_volume_that_ignores_case() {
        let dir = scratch("case");
        let path = dir.join("README.md");
        fs::write(&path, "old").unwrap();
        let other_case = dir.join("readme.md");
        if !other_case.exists() {
            eprintln!("skipped: the volume of {} tells case apart", dir.display());
            return;
        }
        assert_eq!(FileKey::of(&other_case).unwrap(), FileKey::of(&path).unwrap());
        write(&other_case, b"new").unwrap();
        let names: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["README.md"]);
        assert_eq!(fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn a_failed_overwrite_puts_the_old_content_back() {
        let dir = scratch("overwrite-fails");
        let path = dir.join("a.txt");
        for old in ["old", "a longer old content"] {
            fs::write(&path, old).unwrap();
            let full = overwrite_with(&path, b"new content", None, |file| {
                file.write_all(b"new co")?;
                Err(io::Error::from(io::ErrorKind::StorageFull))
            });
            assert_eq!(io::Error::from(full.unwrap_err()).kind(), io::ErrorKind::StorageFull);
            assert_eq!(fs::read_to_string(&path).unwrap(), old);
            assert_eq!(names(&dir), ["a.txt"]);
        }
    }

    #[test]
    fn the_old_content_is_aside_for_its_user_alone_while_a_file_is_overwritten() {
        let dir = scratch("overwrite-aside");
        let path = dir.join("a.txt");
        fs::write(&path, "a longer old content").unwrap();
        let stamped = overwrite_with(&path, b"new", None, |file| {
            let aside = names(&dir).into_iter().find(|name| name.ends_with(".old")).unwrap();
            let aside = dir.join(aside);
            assert_eq!(fs::read(&aside).unwrap(), b"a longer old content");
            assert_eq!(fs::metadata(&aside).unwrap().permissions().mode() & 0o777, 0o600);
            file.write_all(b"new")
        });
        assert_eq!(stamped.unwrap(), Stamp::of(&path));
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(names(&dir), ["a.txt"]);
    }

    fn expected(path: &Path) -> Expected {
        Expected {
            stamp: Stamp::of(path),
            fingerprint: Fingerprint::of(&fs::read(path).unwrap()),
            there: false,
        }
    }

    #[test]
    fn a_write_of_another_program_before_the_exchange_refuses_the_save_and_stays() {
        let dir = scratch("race-before");
        let path = dir.join("a.txt");
        fs::write(&path, "base").unwrap();
        let known = expected(&path);
        let refused = write_with(&path, b"ours", Some(&known), &|moment| {
            if moment == Moment::Checked {
                fs::write(&path, "from another program").unwrap();
            }
            Ok(())
        });
        assert!(matches!(refused, Err(WriteError::Changed)), "{refused:?}");
        assert_eq!(fs::read(&path).unwrap(), b"from another program");
        assert_eq!(names(&dir), ["a.txt"]);
    }

    #[test]
    fn a_save_over_a_named_pipe_fails_without_waiting_for_its_reader() {
        let dir = scratch("pipe");
        let path = dir.join("a.txt");
        ide_core::testing::named_pipe(&path);
        let refused = write(&path, b"ours");
        assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert!(!fs::symlink_metadata(&path).unwrap().is_file());
        assert_eq!(names(&dir), ["a.txt"]);
    }

    #[test]
    fn a_write_of_another_program_after_the_exchange_does_not_get_the_saves_stamp() {
        let dir = scratch("race-after");
        let path = dir.join("a.txt");
        fs::write(&path, "base").unwrap();
        for known in [Some(expected(&path)), None] {
            let stamped = write_with(&path, b"ours", known.as_ref(), &|moment| {
                if moment == Moment::Placed {
                    fs::write(&path, "from another program").unwrap();
                }
                Ok(())
            });
            let ours = Expected {
                stamp: stamped.unwrap(),
                fingerprint: Fingerprint::of(b"ours"),
                there: false,
            };
            assert_ne!(ours.stamp, Stamp::of(&path));
            assert!(matches!(write_over(&path, b"later", &ours), Err(WriteError::Changed)));
            assert_eq!(fs::read(&path).unwrap(), b"from another program");
        }
    }

    #[test]
    fn a_guarded_save_keeps_permissions_and_links_and_takes_a_new_date_as_no_change() {
        let dir = scratch("guarded");
        let (path, link) = (dir.join("a.txt"), dir.join("link.txt"));
        fs::write(&path, "base").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        symlink("a.txt", &link).unwrap();
        let known = expected(&path);
        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        let stamped = write_over(&link, b"ours", &known).unwrap();
        assert_eq!(stamped, Stamp::of(&path));
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&path).unwrap(), b"ours");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o7777, 0o640);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "the old file is gone");
    }

    #[test]
    fn a_file_with_hard_links_another_program_wrote_is_not_overwritten() {
        let dir = scratch("race-hardlink");
        let path = dir.join("a.txt");
        fs::write(&path, "base").unwrap();
        fs::hard_link(&path, dir.join("b.txt")).unwrap();
        let known = expected(&path);
        fs::write(dir.join("b.txt"), "from another program").unwrap();
        let refused = overwrite(&path, b"ours", Some(&known), &|_| Ok(()));
        assert!(matches!(refused, Err(WriteError::Changed)), "{refused:?}");
        assert_eq!(fs::read(&path).unwrap(), b"from another program");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "the copy kept aside is gone");

        let known = expected(&path);
        let stamped = overwrite_with(&path, b"ours", Some(&known), |file| {
            file.write_all(b"ours")?;
            fs::write(dir.join("b.txt"), "them")
        });
        let ours = Expected {
            stamp: stamped.unwrap(),
            fingerprint: Fingerprint::of(b"ours"),
            there: false,
        };
        assert!(
            !ours.holds(&path).unwrap(),
            "what they wrote meanwhile is no version of the save"
        );
    }

    #[test]
    fn a_file_in_a_folder_that_takes_no_other_is_overwritten() {
        let dir = scratch("overwrite-folder");
        let folder = dir.join("closed");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("a.txt");
        fs::write(&path, "old").unwrap();
        let before = FileKey::of(&path).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let written = write(&path, b"newer");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        written.unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"newer");
        assert_eq!(FileKey::of(&path).unwrap(), before);
    }

    #[test]
    fn a_save_keeps_the_attributes_but_not_the_time_nor_the_mark_of_a_copy() {
        const TAG: &str = "user.local.ide.test";
        let dir = scratch("attributes");
        let path = dir.join("a.txt");
        fs::write(&path, "old").unwrap();
        let flags = rustix::fs::XattrFlags::empty();
        match rustix::fs::setxattr(&path, TAG, b"red", flags) {
            Err(rustix::io::Errno::NOTSUP) => {
                eprintln!("skipped: {} keeps no extended attributes", dir.display());
                return;
            }
            set => set.unwrap(),
        }
        let marked = rustix::fs::setxattr(&path, ide_mirror::copy_mark::NAME, b"644", flags);
        assert!(marked.is_ok() || !cfg!(target_vendor = "apple"), "{marked:?}");
        for bytes in [&b"new"[..], b""] {
            let old = SystemTime::now() - std::time::Duration::from_secs(86_400);
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(old)
                .unwrap();
            let before = Stamp::of(&path);
            let stamped = write(&path, bytes).unwrap();
            assert_eq!(fs::read(&path).unwrap(), bytes);
            assert_ne!(stamped, before);
            let modified = fs::metadata(&path).unwrap().modified().unwrap();
            assert!(modified.duration_since(old).unwrap().as_secs() > 80_000, "{modified:?}");
            let mut value = [0u8; 16];
            let length = rustix::fs::getxattr(&path, TAG, &mut value[..]).unwrap();
            assert_eq!(&value[..length], b"red");
            assert_eq!(ide_mirror::copy_mark::mode(&path), None);
        }
    }

    #[cfg(target_vendor = "apple")]
    fn run(program: &str, args: &[&str], path: &Path) -> String {
        let out = std::process::Command::new(program)
            .args(args)
            .arg(path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{program} {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn a_save_keeps_the_access_control_list_and_the_flags_of_a_file() {
        let dir = scratch("access-list");
        let path = dir.join("a.txt");
        fs::write(&path, "old").unwrap();
        run("/bin/chmod", &["+a", "everyone deny execute"], &path);
        run("/usr/bin/chflags", &["hidden"], &path);
        write(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        let listed = run("/bin/ls", &["-leO"], &path);
        assert!(
            listed.contains("everyone deny execute") && listed.contains("hidden"),
            "{listed}"
        );
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn a_save_a_locked_file_refuses_leaves_nothing_behind() {
        let dir = scratch("locked");
        let path = dir.join("a.txt");
        fs::write(&path, "old").unwrap();
        for (program, lock, unlock) in [
            ("/usr/bin/chflags", &["uchg"][..], &["nouchg"][..]),
            ("/bin/chmod", &["+a", "everyone deny delete"], &["-N"]),
        ] {
            run(program, lock, &path);
            let refused = write(&path, b"new");
            run(program, unlock, &path);
            assert!(refused.is_err(), "{program}");
            assert_eq!(fs::read(&path).unwrap(), b"old");
            assert_eq!(names(&dir), ["a.txt"], "{program}");
        }
    }
}
