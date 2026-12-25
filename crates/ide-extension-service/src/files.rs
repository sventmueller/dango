//! The file system an extension sees: its work folder and nothing else. The service itself opens no file; each step is a
//! question to the app, which keeps the folder's bounds (E551).

#![expect(
    unreachable_pub,
    reason = "the generated bindings hand the resource types on as public"
)]

use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use ide_extension_wire::{FileAnswer, FileCall, FileError, FileKind, HostAnswer, HostCall, Listed, Stat};
use wasmtime::component::{HasSelf, Linker, Resource};
use wasmtime_wasi::p2::{
    DynInputStream, DynOutputStream, InputStream, OutputStream, Pollable, StreamError, StreamResult,
};

use crate::host::State;
use crate::line::Asker;

mod generated {
    wasmtime::component::bindgen!({
        path: "wit/files",
        world: "files",
        imports: { default: trappable },
        require_store_data_send: true,
        with: {
            "wasi:io": wasmtime_wasi::p2::bindings::sync::io,
            "wasi:clocks": wasmtime_wasi::p2::bindings::clocks,
            "wasi:filesystem/types.descriptor": super::Place,
            "wasi:filesystem/types.directory-entry-stream": super::Entries,
        },
    });
}

use generated::wasi::filesystem::{preopens, types};
use types::{DescriptorFlags, DescriptorStat, DescriptorType, ErrorCode, NewTimestamp, OpenFlags, PathFlags};

/// The most bytes one step reads or writes.
const STEP: usize = 256 * 1024;

/// A file or folder the guest has open: only its path in the work folder, empty for the folder itself.
#[derive(Debug, Clone)]
pub struct Place {
    path: String,
    folder: bool,
    write: bool,
    listing: Listing,
}

/// What an open folder tells of its entries.
#[derive(Debug, Clone)]
enum Listing {
    /// What is there at each reading, for a folder that stays open while the guest runs.
    Anew,
    /// What was there at the first reading. The guest's file library reads a large folder in several goes, each skipping
    /// as many entries as it has seen, so one it empties meanwhile would lose entries from a fresh list.
    Once(Option<Arc<[Listed]>>),
}

impl Listing {
    fn known(&self) -> Option<Arc<[Listed]>> {
        match self {
            Listing::Anew => None,
            Listing::Once(entries) => entries.clone(),
        }
    }

    fn learn(&mut self, found: &Arc<[Listed]>) {
        if let Listing::Once(entries) = self {
            *entries = Some(Arc::clone(found));
        }
    }
}

pub struct Entries {
    all: Arc<[Listed]>,
    next: usize,
}

impl Entries {
    fn next(&mut self) -> Option<Listed> {
        let entry = self.all.get(self.next).cloned()?;
        self.next += 1;
        Some(entry)
    }
}

/// The outer error ends the guest, the inner one is the guest's to handle.
type Outcome<T> = wasmtime::Result<Result<T, ErrorCode>>;

/// Hands on the guest's error of an [`Outcome`] and keeps the value.
macro_rules! give {
    ($outcome:expr) => {
        match $outcome {
            Ok(value) => value,
            Err(code) => return Ok(Err(code)),
        }
    };
}

pub(crate) fn add_to_linker(linker: &mut Linker<State>) -> wasmtime::Result<()> {
    types::add_to_linker::<_, HasSelf<_>>(linker, |state| state)?;
    preopens::add_to_linker::<_, HasSelf<_>>(linker, |state| state)
}

/// `path` as seen from the folder `from`, without `.` and `..`; an error for one that leaves the work folder.
fn join(from: &str, path: &str) -> Result<String, ErrorCode> {
    if path.starts_with('/') || path.contains('\0') {
        return Err(ErrorCode::NotPermitted);
    }
    let mut parts: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop().ok_or(ErrorCode::NotPermitted)?;
            }
            name => parts.push(name),
        }
    }
    Ok(parts.join("/"))
}

fn code(error: FileError) -> ErrorCode {
    match error {
        FileError::Missing => ErrorCode::NoEntry,
        FileError::Exists => ErrorCode::Exist,
        FileError::NotAFolder => ErrorCode::NotDirectory,
        FileError::IsAFolder => ErrorCode::IsDirectory,
        FileError::NotEmpty => ErrorCode::NotEmpty,
        FileError::Refused => ErrorCode::NotPermitted,
        FileError::Invalid => ErrorCode::Invalid,
        FileError::Full => ErrorCode::InsufficientSpace,
        FileError::TooMuch => ErrorCode::Quota,
        FileError::Unsupported => ErrorCode::Unsupported,
        FileError::Failed => ErrorCode::Io,
    }
}

fn kind(kind: FileKind) -> DescriptorType {
    match kind {
        FileKind::File => DescriptorType::RegularFile,
        FileKind::Folder => DescriptorType::Directory,
        FileKind::Link => DescriptorType::SymbolicLink,
        FileKind::Other => DescriptorType::Unknown,
    }
}

fn step(app: &Asker, call: FileCall, body: Vec<u8>) -> wasmtime::Result<Result<(FileAnswer, Vec<u8>), FileError>> {
    let (answer, body) = app.ask(HostCall::File(call), body)?;
    Ok(match answer {
        HostAnswer::File(answer) => answer.map(|answer| (answer, body)),
        _ => Err(FileError::Failed),
    })
}

impl State {
    fn step(&self, call: FileCall) -> Outcome<FileAnswer> {
        Ok(step(&self.app, call, Vec::new())?
            .map(|(answer, _)| answer)
            .map_err(code))
    }

    fn plain(&self, call: FileCall) -> Outcome<()> {
        Ok(self.step(call)?.map(drop))
    }

    fn look(&self, path: String, follow: bool) -> Outcome<Stat> {
        Ok(match self.step(FileCall::Stat { path, follow })? {
            Ok(FileAnswer::Stat(stat)) => Ok(stat),
            Ok(_) => Err(ErrorCode::Io),
            Err(code) => Err(code),
        })
    }

    fn place(&self, place: &Resource<Place>) -> wasmtime::Result<Place> {
        Ok(self.table.get(place)?.clone())
    }

    /// The path `path` seen from the open folder `from`.
    fn seen_from(&self, from: &Resource<Place>, path: &str) -> Outcome<String> {
        let from = self.place(from)?;
        if !from.folder {
            return Ok(Err(ErrorCode::NotDirectory));
        }
        Ok(join(&from.path, path))
    }

    fn output(&mut self, place: &Resource<Place>, offset: Option<u64>) -> Outcome<Resource<DynOutputStream>> {
        let place = self.place(place)?;
        if place.folder || !place.write {
            return Ok(Err(ErrorCode::BadDescriptor));
        }
        let stream = Writing {
            app: self.app.clone(),
            path: place.path,
            offset,
        };
        Ok(Ok(self.table.push(Box::new(stream) as DynOutputStream)?))
    }
}

fn details(stat: Stat) -> DescriptorStat {
    let time = Some(types::Datetime {
        seconds: stat.modified,
        nanoseconds: 0,
    });
    DescriptorStat {
        type_: kind(stat.kind),
        link_count: 1,
        size: stat.size,
        data_access_timestamp: time,
        data_modification_timestamp: time,
        status_change_timestamp: time,
    }
}

fn hash(stat: Stat) -> types::MetadataHashValue {
    types::MetadataHashValue {
        lower: stat.number,
        upper: stat.modified,
    }
}

impl preopens::Host for State {
    fn get_directories(&mut self) -> wasmtime::Result<Vec<(Resource<Place>, String)>> {
        let folder = Place {
            path: String::new(),
            folder: true,
            write: true,
            listing: Listing::Anew,
        };
        let mut all = Vec::new();
        for name in [".".to_string(), self.work.clone()] {
            all.push((self.table.push(folder.clone())?, name));
        }
        Ok(all)
    }
}

impl types::Host for State {
    fn filesystem_error_code(
        &mut self,
        error: Resource<wasmtime_wasi::p2::IoError>,
    ) -> wasmtime::Result<Option<ErrorCode>> {
        Ok(self
            .table
            .get(&error)?
            .downcast_ref::<Failed>()
            .map(|failed| code(failed.0)))
    }
}

impl types::HostDirectoryEntryStream for State {
    fn read_directory_entry(&mut self, entries: Resource<Entries>) -> Outcome<Option<types::DirectoryEntry>> {
        let next = self.table.get_mut(&entries)?.next();
        Ok(Ok(next.map(|entry| types::DirectoryEntry {
            type_: kind(entry.kind),
            name: entry.name,
        })))
    }

    fn drop(&mut self, entries: Resource<Entries>) -> wasmtime::Result<()> {
        self.table.delete(entries)?;
        Ok(())
    }
}

impl types::HostDescriptor for State {
    fn read_via_stream(&mut self, place: Resource<Place>, offset: u64) -> Outcome<Resource<DynInputStream>> {
        let place = self.place(&place)?;
        if place.folder {
            return Ok(Err(ErrorCode::IsDirectory));
        }
        let stream = Reading {
            app: self.app.clone(),
            path: place.path,
            offset,
        };
        Ok(Ok(self.table.push(Box::new(stream) as DynInputStream)?))
    }

    fn write_via_stream(&mut self, place: Resource<Place>, offset: u64) -> Outcome<Resource<DynOutputStream>> {
        self.output(&place, Some(offset))
    }

    fn append_via_stream(&mut self, place: Resource<Place>) -> Outcome<Resource<DynOutputStream>> {
        self.output(&place, None)
    }

    fn advise(&mut self, _: Resource<Place>, _: u64, _: u64, _: types::Advice) -> Outcome<()> {
        Ok(Ok(()))
    }

    fn sync_data(&mut self, _: Resource<Place>) -> Outcome<()> {
        Ok(Ok(()))
    }

    fn get_flags(&mut self, place: Resource<Place>) -> Outcome<DescriptorFlags> {
        let place = self.place(&place)?;
        let mut flags = DescriptorFlags::READ;
        if place.write && place.folder {
            flags |= DescriptorFlags::MUTATE_DIRECTORY;
        } else if place.write {
            flags |= DescriptorFlags::WRITE;
        }
        Ok(Ok(flags))
    }

    fn get_type(&mut self, place: Resource<Place>) -> Outcome<DescriptorType> {
        Ok(Ok(if self.place(&place)?.folder {
            DescriptorType::Directory
        } else {
            DescriptorType::RegularFile
        }))
    }

    fn set_size(&mut self, place: Resource<Place>, size: u64) -> Outcome<()> {
        let place = self.place(&place)?;
        if !place.write {
            return Ok(Err(ErrorCode::BadDescriptor));
        }
        self.plain(FileCall::SetSize { path: place.path, size })
    }

    fn set_times(&mut self, _: Resource<Place>, _: NewTimestamp, _: NewTimestamp) -> Outcome<()> {
        Ok(Err(ErrorCode::Unsupported))
    }

    fn read(&mut self, place: Resource<Place>, length: u64, offset: u64) -> Outcome<(Vec<u8>, bool)> {
        let path = self.place(&place)?.path;
        let length = u32::try_from(length.min(STEP as u64)).unwrap_or(u32::MAX);
        let read = step(&self.app, FileCall::Read { path, offset, length }, Vec::new())?;
        Ok(read.map(|(_, bytes)| (bytes.clone(), bytes.is_empty())).map_err(code))
    }

    fn write(&mut self, place: Resource<Place>, mut bytes: Vec<u8>, offset: u64) -> Outcome<u64> {
        let place = self.place(&place)?;
        if !place.write {
            return Ok(Err(ErrorCode::BadDescriptor));
        }
        bytes.truncate(STEP);
        let written = bytes.len() as u64;
        let call = FileCall::Write {
            path: place.path,
            offset: Some(offset),
        };
        Ok(step(&self.app, call, bytes)?.map(|_| written).map_err(code))
    }

    fn read_directory(&mut self, place: Resource<Place>) -> Outcome<Resource<Entries>> {
        let open = self.place(&place)?;
        let all = match open.listing.known() {
            Some(entries) => entries,
            None => match give!(self.step(FileCall::List { path: open.path })?) {
                FileAnswer::Entries(entries) => Arc::from(entries),
                _ => return Ok(Err(ErrorCode::Io)),
            },
        };
        self.table.get_mut(&place)?.listing.learn(&all);
        Ok(Ok(self.table.push(Entries { all, next: 0 })?))
    }

    fn sync(&mut self, _: Resource<Place>) -> Outcome<()> {
        Ok(Ok(()))
    }

    fn create_directory_at(&mut self, from: Resource<Place>, path: String) -> Outcome<()> {
        let path = give!(self.seen_from(&from, &path)?);
        self.plain(FileCall::MakeFolder { path })
    }

    fn stat(&mut self, place: Resource<Place>) -> Outcome<DescriptorStat> {
        let path = self.place(&place)?.path;
        Ok(self.look(path, true)?.map(details))
    }

    fn stat_at(&mut self, from: Resource<Place>, flags: PathFlags, path: String) -> Outcome<DescriptorStat> {
        let path = give!(self.seen_from(&from, &path)?);
        Ok(self.look(path, flags.contains(PathFlags::SYMLINK_FOLLOW))?.map(details))
    }

    fn set_times_at(
        &mut self,
        _: Resource<Place>,
        _: PathFlags,
        _: String,
        _: NewTimestamp,
        _: NewTimestamp,
    ) -> Outcome<()> {
        Ok(Err(ErrorCode::Unsupported))
    }

    fn link_at(&mut self, _: Resource<Place>, _: PathFlags, _: String, _: Resource<Place>, _: String) -> Outcome<()> {
        Ok(Err(ErrorCode::NotPermitted))
    }

    fn open_at(
        &mut self,
        from: Resource<Place>,
        _: PathFlags,
        path: String,
        how: OpenFlags,
        flags: DescriptorFlags,
    ) -> Outcome<Resource<Place>> {
        let path = give!(self.seen_from(&from, &path)?);
        let wants_folder = how.contains(OpenFlags::DIRECTORY);
        let changes = OpenFlags::CREATE | OpenFlags::EXCLUSIVE | OpenFlags::TRUNCATE;
        let found = if wants_folder || !how.intersects(changes) {
            self.look(path.clone(), true)?
        } else {
            let call = FileCall::Open {
                path: path.clone(),
                create: how.contains(OpenFlags::CREATE),
                exclusive: how.contains(OpenFlags::EXCLUSIVE),
                truncate: how.contains(OpenFlags::TRUNCATE),
            };
            match give!(self.step(call)?) {
                FileAnswer::Stat(stat) => Ok(stat),
                _ => Err(ErrorCode::Io),
            }
        };
        let folder = give!(found).kind == FileKind::Folder;
        if wants_folder && !folder {
            return Ok(Err(ErrorCode::NotDirectory));
        }
        let write = flags.intersects(DescriptorFlags::WRITE | DescriptorFlags::MUTATE_DIRECTORY);
        if folder && flags.contains(DescriptorFlags::WRITE) {
            return Ok(Err(ErrorCode::IsDirectory));
        }
        Ok(Ok(self.table.push(Place {
            path,
            folder,
            write,
            listing: Listing::Once(None),
        })?))
    }

    fn readlink_at(&mut self, from: Resource<Place>, path: String) -> Outcome<String> {
        let path = give!(self.seen_from(&from, &path)?);
        Ok(match give!(self.step(FileCall::ReadLink { path })?) {
            FileAnswer::Target(target) => Ok(target),
            _ => Err(ErrorCode::Io),
        })
    }

    fn remove_directory_at(&mut self, from: Resource<Place>, path: String) -> Outcome<()> {
        let path = give!(self.seen_from(&from, &path)?);
        self.plain(FileCall::RemoveFolder { path })
    }

    fn rename_at(&mut self, from: Resource<Place>, old: String, to: Resource<Place>, new: String) -> Outcome<()> {
        let from = give!(self.seen_from(&from, &old)?);
        let to = give!(self.seen_from(&to, &new)?);
        self.plain(FileCall::Rename { from, to })
    }

    fn symlink_at(&mut self, _: Resource<Place>, _: String, _: String) -> Outcome<()> {
        Ok(Err(ErrorCode::NotPermitted))
    }

    fn unlink_file_at(&mut self, from: Resource<Place>, path: String) -> Outcome<()> {
        let path = give!(self.seen_from(&from, &path)?);
        self.plain(FileCall::RemoveFile { path })
    }

    fn is_same_object(&mut self, one: Resource<Place>, other: Resource<Place>) -> wasmtime::Result<bool> {
        Ok(self.place(&one)?.path == self.place(&other)?.path)
    }

    fn metadata_hash(&mut self, place: Resource<Place>) -> Outcome<types::MetadataHashValue> {
        let path = self.place(&place)?.path;
        Ok(self.look(path, true)?.map(hash))
    }

    fn metadata_hash_at(
        &mut self,
        from: Resource<Place>,
        flags: PathFlags,
        path: String,
    ) -> Outcome<types::MetadataHashValue> {
        let path = give!(self.seen_from(&from, &path)?);
        Ok(self.look(path, flags.contains(PathFlags::SYMLINK_FOLLOW))?.map(hash))
    }

    fn drop(&mut self, place: Resource<Place>) -> wasmtime::Result<()> {
        self.table.delete(place)?;
        Ok(())
    }
}

/// A step on an open file that failed, for the guest to ask why.
#[derive(Debug)]
struct Failed(FileError);

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl std::error::Error for Failed {}

struct Reading {
    app: Asker,
    path: String,
    offset: u64,
}

#[async_trait]
impl Pollable for Reading {
    async fn ready(&mut self) {}
}

impl InputStream for Reading {
    fn read(&mut self, size: usize) -> StreamResult<Bytes> {
        if size == 0 {
            return Ok(Bytes::new());
        }
        let call = FileCall::Read {
            path: self.path.clone(),
            offset: self.offset,
            length: u32::try_from(size.min(STEP)).unwrap_or(u32::MAX),
        };
        match step(&self.app, call, Vec::new()).map_err(StreamError::Trap)? {
            Ok((_, bytes)) if bytes.is_empty() => Err(StreamError::Closed),
            Ok((_, bytes)) => {
                self.offset += bytes.len() as u64;
                Ok(bytes.into())
            }
            Err(error) => Err(StreamError::LastOperationFailed(Failed(error).into())),
        }
    }
}

struct Writing {
    app: Asker,
    path: String,
    /// Where the next bytes go; at the end of the file if there is none.
    offset: Option<u64>,
}

#[async_trait]
impl Pollable for Writing {
    async fn ready(&mut self) {}
}

impl OutputStream for Writing {
    fn write(&mut self, bytes: Bytes) -> StreamResult<()> {
        if bytes.len() > STEP {
            return Err(StreamError::trap("more was written than allowed"));
        }
        let length = bytes.len() as u64;
        let call = FileCall::Write {
            path: self.path.clone(),
            offset: self.offset,
        };
        match step(&self.app, call, bytes.to_vec()).map_err(StreamError::Trap)? {
            Ok(_) => {
                self.offset = self.offset.map(|offset| offset + length);
                Ok(())
            }
            Err(error) => Err(StreamError::LastOperationFailed(Failed(error).into())),
        }
    }

    fn flush(&mut self) -> StreamResult<()> {
        Ok(())
    }

    fn check_write(&mut self) -> StreamResult<usize> {
        Ok(STEP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_stays_in_the_work_folder() {
        assert_eq!(join("a/b", "../c/./d").unwrap(), "a/c/d");
        assert_eq!(join("", ".").unwrap(), "");
        for out in ["..", "a/../..", "/etc/passwd", "a/../../b", "a\0b"] {
            assert!(matches!(join("", out), Err(ErrorCode::NotPermitted)), "{out:?}");
        }
        assert!(matches!(join("a", "../../b"), Err(ErrorCode::NotPermitted)));
    }

    #[test]
    fn a_folder_the_guest_opened_keeps_the_entries_of_its_first_reading() {
        let found = |names: &[&str]| -> Arc<[Listed]> {
            names
                .iter()
                .map(|name| Listed {
                    name: (*name).into(),
                    kind: FileKind::File,
                })
                .collect()
        };
        let mut opened = Listing::Once(None);
        assert_eq!(opened.known(), None);
        opened.learn(&found(&["a", "b"]));
        assert_eq!(opened.known(), Some(found(&["a", "b"])));
        let mut always = Listing::Anew;
        always.learn(&found(&["a", "b"]));
        assert_eq!(always.known(), None);
    }
}
