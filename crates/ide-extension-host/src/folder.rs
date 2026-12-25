//! The files an extension may touch: its work folder and, only to read, the project it works for. A path is followed to
//! where it really leads before anything is opened, so neither `..` nor a symbolic link leaves the folder (E551).

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ide_extension_wire::{FileAnswer, FileCall, FileError, FileKind, Listed, Stat};

/// The most an extension writes itself while it runs; what it downloads has limits of its own.
const WRITTEN: u64 = 512 * 1024 * 1024;

/// The most entries of a folder it is told.
const LISTED: usize = 20_000;

/// The most one step reads.
const STEP: u32 = 1024 * 1024;

/// The largest file of the project it may read.
const PROJECT_FILE: u64 = 16 * 1024 * 1024;

/// A folder with everything an extension reaches in it.
pub(crate) struct Folder {
    /// Without symbolic links.
    root: PathBuf,
    written: AtomicU64,
}

type Answer = Result<(FileAnswer, Vec<u8>), FileError>;

impl Folder {
    /// The folder `root`, made if it is not there.
    pub(crate) fn new(root: &Path) -> io::Result<Folder> {
        fs::create_dir_all(root)?;
        Folder::existing(root)
    }

    pub(crate) fn existing(root: &Path) -> io::Result<Folder> {
        Ok(Folder {
            root: fs::canonicalize(root)?,
            written: AtomicU64::new(0),
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Where `path` really is: its folder with every link followed and, with `follow`, the last part too. What is there
    /// need not exist, but its folder does.
    pub(crate) fn resolve(&self, path: &str, follow: bool) -> Result<PathBuf, FileError> {
        let parts = parts(path)?;
        let Some((name, folders)) = parts.split_last() else {
            return Ok(self.root.clone());
        };
        let parent = self.root.join(folders.iter().collect::<PathBuf>());
        let parent = self.inside(&fs::canonicalize(parent).map_err(error)?)?;
        let full = parent.join(name);
        match fs::symlink_metadata(&full) {
            Ok(found) if found.is_symlink() && follow => self.inside(&fs::canonicalize(&full).map_err(error)?),
            Ok(_) => Ok(full),
            Err(why) if why.kind() == io::ErrorKind::NotFound => Ok(full),
            Err(why) => Err(error(why)),
        }
    }

    /// As [`resolve`](Self::resolve), first making the folders on the way that are not there.
    pub(crate) fn resolve_making(&self, path: &str) -> Result<PathBuf, FileError> {
        let parts = parts(path)?;
        let mut way = self.root.clone();
        for name in &parts[..parts.len().saturating_sub(1)] {
            way.push(name);
            match fs::create_dir(&way) {
                Ok(()) => {}
                Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {
                    way = self.inside(&fs::canonicalize(&way).map_err(error)?)?;
                }
                Err(why) => return Err(error(why)),
            }
        }
        self.resolve(path, true)
    }

    fn inside(&self, real: &Path) -> Result<PathBuf, FileError> {
        if real.starts_with(&self.root) {
            Ok(real.to_path_buf())
        } else {
            Err(FileError::Refused)
        }
    }

    /// A file of the folder as a whole, for reading the project.
    pub(crate) fn read_file(&self, path: &str) -> Result<Vec<u8>, FileError> {
        let file = self.open(path, OpenOptions::new().read(true))?;
        let mut bytes = Vec::new();
        file.take(PROJECT_FILE + 1).read_to_end(&mut bytes).map_err(error)?;
        if bytes.len() as u64 > PROJECT_FILE {
            return Err(FileError::TooMuch);
        }
        Ok(bytes)
    }

    /// Lets the user run the file at `path`.
    pub(crate) fn make_executable(&self, path: &str) -> Result<(), FileError> {
        let file = self.open(path, OpenOptions::new().read(true))?;
        let mode = file.metadata().map_err(error)?.permissions().mode();
        file.set_permissions(fs::Permissions::from_mode(mode & 0o777 | 0o755))
            .map_err(error)
    }

    /// Opens the ordinary file at `path`; anything else, such as a pipe, could block for good.
    fn open(&self, path: &str, how: &mut OpenOptions) -> Result<File, FileError> {
        let path = self.resolve(path, true)?;
        let found = fs::symlink_metadata(&path).map_err(error)?;
        if found.is_dir() {
            return Err(FileError::IsAFolder);
        }
        if !found.is_file() {
            return Err(FileError::Refused);
        }
        how.custom_flags(libc::O_NOFOLLOW).open(path).map_err(error)
    }

    /// Does what an extension asked with `call`; `body` is what it writes.
    pub(crate) fn step(&self, call: FileCall, body: &[u8]) -> Answer {
        let plain = |answer| Ok((answer, Vec::new()));
        match call {
            FileCall::Stat { path, follow } => {
                let found = fs::symlink_metadata(self.resolve(&path, follow)?).map_err(error)?;
                plain(FileAnswer::Stat(stat(&found)))
            }
            FileCall::List { path } => plain(FileAnswer::Entries(self.list(&path)?)),
            FileCall::MakeFolder { path } => {
                fs::create_dir(self.resolve(&path, false)?).map_err(error)?;
                plain(FileAnswer::Done)
            }
            FileCall::Open {
                path,
                create,
                exclusive,
                truncate,
            } => plain(FileAnswer::Stat(self.look_or_make(&path, create, exclusive, truncate)?)),
            FileCall::Read { path, offset, length } => {
                let mut file = self.open(&path, OpenOptions::new().read(true))?;
                file.seek(SeekFrom::Start(offset)).map_err(error)?;
                let mut bytes = Vec::new();
                file.take(length.min(STEP).into())
                    .read_to_end(&mut bytes)
                    .map_err(error)?;
                Ok((FileAnswer::Done, bytes))
            }
            FileCall::Write { path, offset } => {
                self.count(body.len() as u64)?;
                let mut file = self.open(&path, OpenOptions::new().write(true))?;
                let at = offset.map_or(SeekFrom::End(0), SeekFrom::Start);
                file.seek(at).map_err(error)?;
                file.write_all(body).map_err(error)?;
                plain(FileAnswer::Done)
            }
            FileCall::SetSize { path, size } => {
                let file = self.open(&path, OpenOptions::new().write(true))?;
                let now = file.metadata().map_err(error)?.len();
                self.count(size.saturating_sub(now))?;
                file.set_len(size).map_err(error)?;
                plain(FileAnswer::Done)
            }
            FileCall::ReadLink { path } => {
                let target = fs::read_link(self.resolve(&path, false)?).map_err(error)?;
                let target = target.into_os_string().into_string().map_err(|_| FileError::Invalid)?;
                plain(FileAnswer::Target(target))
            }
            FileCall::RemoveFile { path } => {
                fs::remove_file(self.not_root(&path)?).map_err(error)?;
                plain(FileAnswer::Done)
            }
            FileCall::RemoveFolder { path } => {
                fs::remove_dir(self.not_root(&path)?).map_err(error)?;
                plain(FileAnswer::Done)
            }
            FileCall::Rename { from, to } => {
                fs::rename(self.not_root(&from)?, self.not_root(&to)?).map_err(error)?;
                plain(FileAnswer::Done)
            }
        }
    }

    fn not_root(&self, path: &str) -> Result<PathBuf, FileError> {
        let found = self.resolve(path, false)?;
        if found == self.root {
            Err(FileError::Refused)
        } else {
            Ok(found)
        }
    }

    /// Counts what is written against the extension's limit.
    fn count(&self, bytes: u64) -> Result<(), FileError> {
        let before = self.written.fetch_add(bytes.min(WRITTEN), Ordering::Relaxed);
        if bytes > WRITTEN || before.saturating_add(bytes) > WRITTEN {
            return Err(FileError::TooMuch);
        }
        Ok(())
    }

    fn list(&self, path: &str) -> Result<Vec<Listed>, FileError> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(self.resolve(path, true)?).map_err(error)? {
            let entry = entry.map_err(error)?;
            if entries.len() == LISTED {
                return Err(FileError::TooMuch);
            }
            // A name that is not UTF-8 cannot be told.
            if let Ok(name) = entry.file_name().into_string() {
                let kind = entry.file_type().map_err(error)?;
                entries.push(Listed {
                    name,
                    kind: kind_of(kind),
                });
            }
        }
        Ok(entries)
    }

    fn look_or_make(&self, path: &str, create: bool, exclusive: bool, truncate: bool) -> Result<Stat, FileError> {
        let real = self.resolve(path, !exclusive)?;
        match fs::symlink_metadata(&real) {
            Ok(_) if exclusive => return Err(FileError::Exists),
            Ok(_) if truncate => {
                self.open(path, OpenOptions::new().write(true))?
                    .set_len(0)
                    .map_err(error)?;
            }
            Ok(_) => {}
            Err(why) if why.kind() == io::ErrorKind::NotFound && create => {
                let mut how = OpenOptions::new();
                how.write(true).create_new(true).open(&real).map_err(error)?;
            }
            Err(why) => return Err(error(why)),
        }
        fs::symlink_metadata(&real).map(|found| stat(&found)).map_err(error)
    }
}

/// The names `path` goes through; an error for one that starts at the top or goes up.
fn parts(path: &str) -> Result<Vec<&str>, FileError> {
    if path.contains('\0') {
        return Err(FileError::Invalid);
    }
    let mut parts = Vec::new();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => parts.push(name.to_str().ok_or(FileError::Invalid)?),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err(FileError::Refused),
        }
    }
    Ok(parts)
}

fn kind_of(kind: fs::FileType) -> FileKind {
    if kind.is_file() {
        FileKind::File
    } else if kind.is_dir() {
        FileKind::Folder
    } else if kind.is_symlink() {
        FileKind::Link
    } else {
        FileKind::Other
    }
}

fn stat(found: &Metadata) -> Stat {
    Stat {
        kind: kind_of(found.file_type()),
        size: found.len(),
        modified: u64::try_from(found.mtime()).unwrap_or(0),
        number: found.ino(),
    }
}

#[expect(clippy::needless_pass_by_value, reason = "it stands in map_err")]
fn error(error: io::Error) -> FileError {
    match error.kind() {
        io::ErrorKind::NotFound => FileError::Missing,
        io::ErrorKind::AlreadyExists => FileError::Exists,
        io::ErrorKind::NotADirectory => FileError::NotAFolder,
        io::ErrorKind::IsADirectory => FileError::IsAFolder,
        io::ErrorKind::DirectoryNotEmpty => FileError::NotEmpty,
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => FileError::Refused,
        io::ErrorKind::InvalidInput | io::ErrorKind::InvalidFilename => FileError::Invalid,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => FileError::Full,
        _ if error.raw_os_error() == Some(libc::ELOOP) => FileError::Refused,
        _ => FileError::Failed,
    }
}

/// `error` in words for an extension.
pub(crate) fn words(error: FileError) -> &'static str {
    match error {
        FileError::Missing => "there is no such file",
        FileError::Exists => "it is already there",
        FileError::NotAFolder => "it is not a folder",
        FileError::IsAFolder => "it is a folder",
        FileError::NotEmpty => "the folder is not empty",
        FileError::Refused => "it lies outside the folder the extension may use",
        FileError::Invalid => "the path cannot be used",
        FileError::Full => "the disk is full",
        FileError::TooMuch => "it is more than an extension may read or write",
        FileError::Unsupported => "that is not supported",
        FileError::Failed => "the file could not be read or written",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn write(folder: &Folder, path: &str, text: &str) -> Result<(), FileError> {
        folder.step(
            FileCall::Open {
                path: path.into(),
                create: true,
                exclusive: false,
                truncate: true,
            },
            &[],
        )?;
        let call = FileCall::Write {
            path: path.into(),
            offset: Some(0),
        };
        folder.step(call, text.as_bytes()).map(drop)
    }

    #[test]
    fn a_file_is_made_written_read_and_removed() {
        let dir = ide_core::testing::scratch("ext-folder");
        let folder = Folder::new(&dir.join("work")).unwrap();
        write(&folder, "a.txt", "hello").unwrap();
        let read = FileCall::Read {
            path: "a.txt".into(),
            offset: 1,
            length: 3,
        };
        assert_eq!(folder.step(read, &[]).unwrap().1, b"ell");
        folder.make_executable("a.txt").unwrap();
        assert!(ide_process::tool::is_executable(&dir.join("work/a.txt")));
        let FileAnswer::Entries(entries) = folder.step(FileCall::List { path: String::new() }, &[]).unwrap().0 else {
            panic!("no entries");
        };
        assert_eq!(entries.len(), 1);
        folder.step(FileCall::RemoveFile { path: "a.txt".into() }, &[]).unwrap();
        let gone = FileCall::Stat {
            path: "a.txt".into(),
            follow: true,
        };
        assert_eq!(folder.step(gone, &[]), Err(FileError::Missing));
    }

    #[test]
    fn neither_dots_nor_links_leave_the_folder() {
        let dir = ide_core::testing::scratch("ext-escape");
        fs::write(dir.join("secret"), "x").unwrap();
        let folder = Folder::new(&dir.join("work")).unwrap();
        symlink("../secret", dir.join("work/file")).unwrap();
        symlink("..", dir.join("work/up")).unwrap();
        for path in ["../secret", "/etc/hosts", "file", "up/secret", "a/../../secret"] {
            let read = FileCall::Read {
                path: path.into(),
                offset: 0,
                length: 1,
            };
            assert_eq!(folder.step(read, &[]), Err(FileError::Refused), "{path}");
            assert_eq!(write(&folder, path, "y"), Err(FileError::Refused), "{path}");
        }
        assert_eq!(folder.resolve_making("up/new/file"), Err(FileError::Refused));
        let away = FileCall::Rename {
            from: "file".into(),
            to: "../moved".into(),
        };
        assert_eq!(folder.step(away, &[]), Err(FileError::Refused));
        let all = FileCall::RemoveFolder { path: ".".into() };
        assert_eq!(folder.step(all, &[]), Err(FileError::Refused));
        assert_eq!(fs::read_to_string(dir.join("secret")).unwrap(), "x");
        assert!(!dir.join("new").exists());
    }

    #[test]
    fn what_is_written_has_a_limit() {
        let dir = ide_core::testing::scratch("ext-written");
        let folder = Folder::new(&dir).unwrap();
        write(&folder, "a", "").unwrap();
        let grow = |size| folder.step(FileCall::SetSize { path: "a".into(), size }, &[]);
        assert_eq!(grow(WRITTEN + 1), Err(FileError::TooMuch));
        assert_eq!(write(&folder, "a", "more"), Err(FileError::TooMuch));
    }
}
