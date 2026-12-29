//! Replacing a file as a whole, so that after a crash or a power loss it holds the old content or the new one, never
//! a part or an empty file: the settings, the trusted folders, the thread index and the shell scripts are written so.
//! The flush to the disk empties the drive's cache too, which takes tens of milliseconds, so the main thread hands its
//! writes to a lane, as the settings and state stores do. Small JSON stores read their file here too, so that one that
//! does not parse is kept rather than reset.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fs::{CWD, RenameFlags, renameat_with};
use rustix::io::Errno;

/// The permissions of a new file in the data folder: nobody but the user reads it.
const PRIVATE_MODE: u32 = 0o600;

/// Removes the file at `path`, as a script written with `write` that a later version no longer uses; a file that is
/// not there is no error.
pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Writes `bytes` as the file at `path`, creating its folder: into a new file beside it that is flushed to the disk
/// and then takes its place, after which the folder is flushed, so the new name survives a power loss too. Every
/// write has a scratch file of its own, so two writers of one file at once leave one of the two whole. It returns once
/// the file is on the disk, which is too long a wait for the main thread. A symbolic link at `path` stays, and the
/// file it leads to is replaced, as [`link_target`] says.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, bytes, None, true)
}

/// Writes `bytes` as the file at `path` as [`write`] does but without handing it to the disk: for a cache the app
/// writes again whenever it finds it missing or different, so no reader sees a half-written file and no wait is due.
pub fn write_cache(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, bytes, None, false)
}

/// Writes `bytes` over the file at `path` as [`write`] does, the new file taking the old one's permissions before it
/// takes its place, so a script stays executable throughout.
pub fn write_keeping_permissions(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let permissions = fs::metadata(path)?.permissions();
    replace(path, bytes, Some(permissions), true)
}

/// Writes `bytes` to the file at `path` as [`write_keeping_permissions`] does where there is one, else as a new file:
/// for a file the user chose, which may exist. Its folder has to: one that went away meanwhile is an error the user
/// hears of, not a folder made anew.
pub fn write_chosen(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        fs::metadata(folder)?;
    }
    write_installed(path, bytes)
}

/// Writes `bytes` to the file at `path` as [`write_chosen`] does, but creating its folder: for a file the app puts in
/// a place of its own choice, such as a command or a service.
pub fn write_installed(path: &Path, bytes: &[u8]) -> io::Result<()> {
    match write_keeping_permissions(path, bytes) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => write(path, bytes),
        done => done,
    }
}

/// Writes `bytes` as [`write`] does, for nobody but the user to read from the moment it is there.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, bytes, Some(fs::Permissions::from_mode(0o600)), true)
}

/// Writes the script `text` as [`write_cache`] does, executable from the moment it is there, so whoever starts it runs
/// the old one or the new one.
pub fn write_script(path: &Path, text: &str) -> io::Result<()> {
    replace(path, text.as_bytes(), Some(fs::Permissions::from_mode(0o755)), false)
}

/// The file a write to `path` replaces: where a symbolic link there leads, such as into the user's dotfiles, else
/// `path` itself. An error for a link that leads nowhere or in a circle, whose file may only be out of reach, as on a
/// volume not mounted now; such a link is never replaced by a file.
pub fn link_target(path: &Path) -> io::Result<PathBuf> {
    if is_link(path) {
        fs::canonicalize(path)
    } else {
        Ok(path.to_path_buf())
    }
}

/// Whether `path` is a symbolic link itself, wherever it leads.
pub(crate) fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn replace(path: &Path, bytes: &[u8], permissions: Option<fs::Permissions>, durable: bool) -> io::Result<()> {
    let target = link_target(path)?;
    let permissions = match permissions {
        None if target != path => Some(fs::metadata(&target)?.permissions()),
        given => given,
    };
    let path = target.as_path();
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(dir)?;
    let name = path.file_name().map_or_else(|| "file".into(), |n| n.to_string_lossy());
    let (temporary, mut file) = create_beside(dir, &name)?;
    // The permissions first, so that nobody reads meanwhile what is not theirs.
    let written = permissions
        .map_or(Ok(()), |permissions| file.set_permissions(permissions))
        .and_then(|()| file.write_all(bytes))
        .and_then(|()| if durable { flush(&file, path) } else { Ok(()) })
        .and_then(|()| fs::rename(&temporary, path));
    drop(file);
    if let Err(error) = written {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    // Some file systems refuse to flush a folder; the file has its new content and name either way.
    if durable {
        let _ = File::open(dir).and_then(|folder| flush(&folder, dir));
    }
    Ok(())
}

/// Adds `bytes` at the end of the file at `path`, which it makes in a folder that exists; it returns once they are on
/// the disk, as [`write`] does. A crash meanwhile leaves a part of them, which the reader has to tell.
pub fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let is_new = !path.exists();
    let mode = new_file_mode(dir, &crate::paths::data_dir());
    let mut file = OpenOptions::new().append(true).create(true).mode(mode).open(path)?;
    file.write_all(bytes)?;
    flush(&file, path)?;
    if is_new {
        let _ = File::open(dir).and_then(|folder| flush(&folder, dir));
    }
    Ok(())
}

/// Hands `file` to the disk: std's `sync_all` is `F_FULLFSYNC` on macOS, which also empties the drive's cache, where a
/// plain `fsync` leaves the data there until the drive gets to it, and a power loss before that loses or tears it.
fn flush(file: &File, path: &Path) -> io::Result<()> {
    crate::main_guard::blocking(&format!("a flush to the disk of {}", path.display()));
    file.sync_all()
}

/// Writes `value` as pretty JSON with a final newline, as [`write`] does.
pub fn write_json(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    write(path, &bytes)
}

/// Whether `bytes`, a file's content, are what a write without a flush that a power loss cut off leaves: nothing, or
/// zeros where the data never reached the disk. Such a file holds nothing to keep and may be written over.
pub fn is_torn(bytes: &[u8]) -> bool {
    bytes.iter().all(|b| b.is_ascii_whitespace() || *b == 0)
}

/// The content of the small store at `path`: `None` when there is no file yet or a power loss left it empty.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes).filter(|bytes| !is_torn(bytes))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The value a small JSON store keeps in the file at `path`: `None` when there is no file yet or a power loss left it
/// empty, an error when it holds something else, after a copy was kept beside it as `<name>.bad`. A store must not
/// write over a file it could not read: a newer version may have written it, and what it holds is the user's.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let Some(bytes) = read(path)? else { return Ok(None) };
    serde_json::from_slice(&bytes).map(Some).map_err(|error| {
        let bad = bad_copy(path);
        let kept = if fs::read(&bad).is_ok_and(|kept| kept == bytes) {
            Ok(())
        } else {
            write(&bad, &bytes)
        };
        let copy = match kept {
            Ok(()) => format!("a copy is in {}", bad.display()),
            Err(why) => format!("no copy could be kept: {why}"),
        };
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is unreadable ({error}) and stays as it is; {copy}", path.display()),
        )
    })
}

/// The paths of what lies in `dir`; none when there is no such folder yet. Blocks for the disk.
pub fn entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::read_dir(dir) {
        Ok(entries) => entries.map(|entry| entry.map(|entry| entry.path())).collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// The JSON files of a store that keeps one per item in `dir`, without the copies `read_json` kept; none when there is
/// no such folder yet.
pub fn json_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = entries(dir)?;
    files.retain(|path| path.extension().is_some_and(|ext| ext == "json"));
    Ok(files)
}

/// Writes `bytes` as a new file at `path` in a folder that exists, whole or not at all: an error of kind
/// `AlreadyExists` when there is a file of that name, which stays as it is.
pub fn create(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let name = path.file_name().map_or_else(|| "file".into(), |n| n.to_string_lossy());
    let (temporary, mut file) = create_beside(dir, &name)?;
    let created = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| place_new(&temporary, path, |new, path| fs::hard_link(new, path)));
    let _ = fs::remove_file(&temporary);
    created
}

/// Gives the finished file `new` the name `path` unless that is taken: with `link`, which fails for a taken name, or by
/// a rename on a volume without hard links, such as exFAT.
fn place_new(new: &Path, path: &Path, link: impl Fn(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
    match link(new, path) {
        Err(error) if Errno::from_io_error(&error).is_some_and(|e| e == Errno::PERM || is_unsupported(e)) => {}
        linked => return linked,
    }
    match renameat_with(CWD, new, CWD, path, RenameFlags::NOREPLACE) {
        Err(error) if is_unsupported(error) => take_name(new, path),
        renamed => Ok(renamed?),
    }
}

/// Renames the file `new` to `path` over an empty file it makes there first, which fails for a taken name.
fn take_name(new: &Path, path: &Path) -> io::Result<()> {
    File::create_new(path)?;
    fs::rename(new, path).inspect_err(|_| {
        let _ = fs::remove_file(path);
    })
}

/// Whether `error` says that the file system or the kernel knows no such way to link or rename.
fn is_unsupported(error: Errno) -> bool {
    [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::INVAL, Errno::NOSYS].contains(&error)
}

/// Gives the file or folder `from` the name `to`; an error of kind `AlreadyExists` where something else has that name,
/// which stays as it is. A name that differs only in case is no other one on a volume that ignores case. On a volume
/// that cannot rename so in one step, `to` is looked at right before.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Err(Errno::EXIST) if changes_only_case(from, to)? => fs::rename(from, to),
        Err(error) if is_unsupported(error) => match fs::symlink_metadata(to) {
            Ok(_) if !changes_only_case(from, to)? => Err(io::ErrorKind::AlreadyExists.into()),
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => fs::rename(from, to),
        },
        renamed => Ok(renamed?),
    }
}

/// Whether `from` and `to`, which are both there, are one entry of a folder whose volume ignores case.
fn changes_only_case(from: &Path, to: &Path) -> io::Result<bool> {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    let (old, new) = (fs::symlink_metadata(from)?, fs::symlink_metadata(to)?);
    Ok((old.dev(), old.ino()) == (new.dev(), new.ino()) && lower(from) == lower(to))
}

/// Moves the file at `path`, which could not be read, to `to`, out of the way of the next write.
pub fn set_aside(path: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(path, to)
}

/// Where [`read_json`] keeps a copy of the file at `path` it could not read.
pub fn bad_copy(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bad");
    path.with_file_name(name)
}

/// Keeps the file at `path` under a second name beside it, before a store writes over it, and gives that name; earlier
/// copies stay.
pub fn keep_bad(path: &Path) -> io::Result<PathBuf> {
    let bad = bad_copy(path);
    let mut copy = bad.clone();
    let mut number = 0_u64;
    loop {
        match fs::hard_link(path, &copy) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                number += 1;
                copy = bad.with_extension(format!("bad.{number}"));
            }
            done => return done.map(|()| copy),
        }
    }
}

/// The bytes a file's name may have on the file systems of macOS and Linux.
const LONGEST_NAME: usize = 255;

/// The hidden name `.<name>.<suffix>` of a file beside the one called `name`, which is cut short at the end of a
/// character where the whole would be longer than a name may be.
pub fn scratch_name(name: &str, suffix: &str) -> String {
    let room = LONGEST_NAME.saturating_sub(suffix.len() + 2);
    format!(".{}.{suffix}", &name[..name.floor_char_boundary(room)])
}

/// A new, empty file beside the one called `name` in `dir`, named after it, the process and a counter; in the data
/// folder one only the user may read.
fn create_beside(dir: &Path, name: &str) -> io::Result<(PathBuf, File)> {
    create_beside_in(dir, name, &crate::paths::data_dir())
}

/// The permissions of a new file in `dir`, before the user's mask, where `data` is the data folder.
fn new_file_mode(dir: &Path, data: &Path) -> u32 {
    if dir.starts_with(data) { PRIVATE_MODE } else { 0o666 }
}

fn create_beside_in(dir: &Path, name: &str, data: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mode = new_file_mode(dir, data);
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(scratch_name(name, &format!("{}-{n}.tmp", std::process::id())));
        match OpenOptions::new().write(true).create_new(true).mode(mode).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch;

    #[test]
    fn a_file_is_written_into_a_new_folder_and_replaced_without_a_scratch_file_left() {
        let dir = scratch("atomic-write");
        let path = dir.join("nested/state.json");
        write_json(&path, &serde_json::json!({"a": 1})).unwrap();
        write(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_scratch_name_is_cut_at_a_character_where_it_would_be_too_long() {
        assert_eq!(scratch_name("a.txt", "1-2.tmp"), ".a.txt.1-2.tmp");
        let cut = scratch_name(&"ü".repeat(127), "1-2.tmp");
        assert_eq!(cut, format!(".{}.1-2.tmp", "ü".repeat(123)));
        let dir = scratch("atomic-write-long-name");
        let path = dir.join("ü".repeat(127));
        write(&path, b"one").unwrap();
        write(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn what_is_appended_follows_what_is_there() {
        let dir = scratch("atomic-write-append");
        let path = dir.join("log");
        append(&path, b"one\n").unwrap();
        append(&path, b"two\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one\ntwo\n");
        assert!(append(&dir.join("no folder/log"), b"x").is_err());
    }

    #[test]
    fn a_new_file_in_the_data_folder_is_the_users_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("atomic-write-private");
        let data = dir.join("data");
        fs::create_dir_all(data.join("threads")).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let (inside, _) = create_beside_in(&data.join("threads"), "t.json", &data).unwrap();
        assert_eq!(mode(&inside), 0o600);
        let (outside, _) = create_beside_in(dir.path(), "notes.md", &data).unwrap();
        fs::write(dir.join("plain"), "x").unwrap();
        assert_eq!(mode(&outside), mode(&dir.join("plain")), "as any other file elsewhere");
    }

    #[test]
    fn a_script_written_over_stays_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("atomic-write-mode");
        let path = dir.join("run.sh");
        write(&path, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        write_keeping_permissions(&path, b"#!/bin/sh\necho ok\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"#!/bin/sh\necho ok\n");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(write_keeping_permissions(&dir.join("missing.sh"), b"x").is_err());
    }

    #[test]
    fn a_chosen_file_keeps_its_permissions_and_may_be_new() {
        let dir = scratch("atomic-write-chosen");
        let path = dir.join("out.txt");
        write_chosen(&path, b"first").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        write_chosen(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
        std::os::unix::fs::symlink("nowhere", dir.join("link")).unwrap();
        assert!(
            write_chosen(&dir.join("link"), b"x").is_err(),
            "a link that leads nowhere stays"
        );
        let gone = dir.join("gone");
        let error = write_chosen(&gone.join("out.txt"), b"x").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!gone.exists(), "the folder is not made anew");
        write_installed(&gone.join("out.txt"), b"x").unwrap();
        assert_eq!(fs::read(gone.join("out.txt")).unwrap(), b"x");
    }

    #[test]
    fn a_script_is_executable_whether_it_was_there_or_not() {
        let dir = scratch("atomic-write-script");
        let path = dir.join("run");
        for text in ["#!/bin/sh\nexit 1\n", "#!/bin/sh\n"] {
            write_script(&path, text).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o755);
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_link_stays_and_the_file_it_leads_to_is_replaced_with_its_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = scratch("atomic-write-link");
        fs::create_dir(dir.join("dotfiles")).unwrap();
        let (link, real) = (dir.join("settings.json"), dir.join("dotfiles/settings.json"));
        fs::write(&real, "old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        symlink("dotfiles/settings.json", dir.join("between")).unwrap();
        symlink("between", &link).unwrap();
        write(&link, b"new").unwrap();
        write_keeping_permissions(&link, b"newer").unwrap();
        assert!(is_link(&link) && is_link(&dir.join("between")) && !is_link(&real));
        assert_eq!(fs::read(&real).unwrap(), b"newer");
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fs::read_dir(dir.join("dotfiles")).unwrap().count(), 1);
    }

    #[test]
    fn a_link_that_leads_nowhere_or_in_a_circle_is_refused_and_stays() {
        use std::os::unix::fs::symlink;
        let dir = scratch("atomic-write-dangling");
        let (dangling, circle) = (dir.join("dangling"), dir.join("circle"));
        symlink("missing/settings.json", &dangling).unwrap();
        symlink("circle", &circle).unwrap();
        for link in [&dangling, &circle] {
            assert!(write(link, b"new").is_err());
            assert!(is_link(link));
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_failed_replacement_keeps_the_old_file_and_leaves_no_scratch_file() {
        let dir = scratch("atomic-write-failed");
        let path = dir.join("state.json");
        fs::create_dir_all(path.join("blocker")).unwrap();
        assert!(write(&path, b"new").is_err());
        assert!(path.join("blocker").is_dir());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_new_file_is_created_once_and_never_replaced() {
        let dir = scratch("atomic-create");
        let path = dir.join("notes.md");
        create(&path, b"first").unwrap();
        let again = create(&path, b"second").unwrap_err();
        assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).unwrap(), b"first");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_new_file_is_made_without_hard_links_too_and_still_replaces_none() {
        let dir = scratch("atomic-create-no-links");
        let (new, path) = (dir.join("new"), dir.join("notes.md"));
        for without in [Errno::NOTSUP, Errno::PERM] {
            fs::write(&new, "first").unwrap();
            place_new(&new, &path, |_, _| Err(without.into())).unwrap();
            fs::write(&new, "second").unwrap();
            let taken = place_new(&new, &path, |_, _| Err(without.into())).unwrap_err();
            assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(&path).unwrap(), b"first");
            fs::remove_file(&path).unwrap();
        }
        take_name(&new, &path).unwrap();
        fs::write(&new, "third").unwrap();
        assert_eq!(take_name(&new, &path).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).unwrap(), b"second");
    }

    #[test]
    fn a_rename_never_replaces_another_file_but_may_change_case() {
        let dir = scratch("rename-new");
        fs::write(dir.join("a.txt"), "a").unwrap();
        fs::write(dir.join("b.txt"), "b").unwrap();
        let error = rename_new(&dir.join("a.txt"), &dir.join("b.txt")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "b");
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "a");
        rename_new(&dir.join("a.txt"), &dir.join("A.txt")).unwrap();
        let names: Vec<_> = (fs::read_dir(dir.path()).unwrap())
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(names.iter().any(|name| name == "A.txt"), "{names:?}");
        assert!(!names.iter().any(|name| name == "a.txt"), "{names:?}");
    }

    #[test]
    fn a_store_that_does_not_parse_is_kept_and_copied_once() {
        let dir = scratch("atomic-read-json");
        let path = dir.join("agents.json");
        assert_eq!(read_json::<Vec<u32>>(&path).unwrap(), None, "no file yet");
        fs::write(&path, b"\0\0\n").unwrap();
        assert_eq!(read_json::<Vec<u32>>(&path).unwrap(), None, "torn by a power loss");
        fs::write(&path, b"[1, 2]").unwrap();
        assert_eq!(read_json::<Vec<u32>>(&path).unwrap(), Some(vec![1, 2]));

        fs::write(&path, br#"{"from": "a newer version"}"#).unwrap();
        let error = read_json::<Vec<u32>>(&path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&path).unwrap(), br#"{"from": "a newer version"}"#);
        assert_eq!(fs::read(bad_copy(&path)).unwrap(), br#"{"from": "a newer version"}"#);
        assert!(read_json::<Vec<u32>>(&path).is_err(), "it stays unreadable");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "the file and one copy");
    }

    #[test]
    fn two_writers_of_one_file_at_once_always_leave_one_of_them_whole() {
        let dir = scratch("atomic-write-race");
        let path = dir.join("index.json");
        let writers: Vec<_> = b"ab"
            .iter()
            .map(|&byte| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let content = vec![byte; 64 * 1024];
                    for _ in 0..40 {
                        write(&path, &content).unwrap();
                    }
                })
            })
            .collect();
        for _ in 0..200 {
            if let Ok(bytes) = fs::read(&path) {
                assert_eq!(bytes.len(), 64 * 1024, "a torn file");
                assert!(bytes.iter().all(|b| *b == bytes[0]), "two writers' bytes in one file");
            }
        }
        for writer in writers {
            writer.join().unwrap();
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
