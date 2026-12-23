//! The local history of files (E347): a version of a file after each save and before a change from outside replaces
//! an editor's clean text, with its encoding, byte order mark and line endings. Each version is a description and a
//! text, sealed like the copies of `recovery` where a [`Sealer`] is given, in a folder per file named by a hash of its
//! path; no path is written, so none lies on disk in plain text.
//!
//! Versions are written one after the other on a worker, in the order they were handed in: an older one never
//! overtakes a newer one of the same file.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_core::LockRepairing;
use serde::{Deserialize, Serialize};
use splat_file_state::{Encoding, FileFormat};

use crate::charset::Charset;
use crate::disk;
use crate::document::{LineEnding, LineEndings, Saved, Snapshot};
use crate::recovery::Sealer;
use crate::revision::Revision;
use crate::store::Checksum;
use crate::text::Text;

/// The largest text that gets a history.
pub const LARGEST_FILE: usize = 1 << 20;
/// The most versions one file keeps.
const VERSIONS_PER_FILE: usize = 50;
/// How long a version is kept.
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The most all versions of all files take together.
const TOTAL_BYTES: u64 = 200 << 20;

const DESCRIPTION: &str = "json";
const TEXT: &str = "text";
const FORMAT_VERSION: u32 = 1;

/// Why a version was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    /// The editor saved it.
    Saved,
    /// The editor held it, unchanged, before a change from outside replaced it.
    Replaced,
}

/// A version of a file to keep.
#[derive(Debug, Clone)]
pub struct Version {
    pub(crate) path: PathBuf,
    pub(crate) text: Text,
    pub(crate) format: FileFormat,
    pub(crate) charset: Option<Charset>,
    pub(crate) revision: Revision,
    /// The file is in the copy of a remote workspace, which keeps no history (E207).
    pub(crate) copy: bool,
    pub(crate) reason: Reason,
}

impl Version {
    /// Whether the file gets a history: not a remote workspace's copy, and at most `LARGEST_FILE` long.
    pub fn is_kept(&self) -> bool {
        !self.copy && self.text.len_bytes() <= LARGEST_FILE
    }
}

impl Saved {
    /// What the file now holds, for its local history (E347).
    pub fn version(&self) -> Version {
        Version {
            path: self.path.clone(),
            text: self.text.clone(),
            format: self.format,
            charset: self.charset,
            revision: self.revision,
            copy: self.copy,
            reason: Reason::Saved,
        }
    }
}

impl Snapshot {
    /// The text a change from outside is about to replace, for the local history; `None` without a file.
    pub fn replaced_version(&self) -> Option<Version> {
        Some(Version {
            path: self.path.clone()?,
            text: self.text.clone(),
            format: self.format,
            charset: self.charset,
            revision: self.revision,
            copy: self.copy,
            reason: Reason::Replaced,
        })
    }
}

/// Names one kept version of a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct EntryId(String);

/// A kept version, as the list of versions shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: EntryId,
    /// When it was kept.
    pub kept: SystemTime,
    pub reason: Reason,
    /// The document's revision it was.
    pub revision: Revision,
}

/// A kept version read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub text: String,
    /// The encoding's name: `utf-8`, `utf-16le`, `utf-16be` or that of a [`Charset`].
    pub encoding: String,
    pub bom: bool,
    pub line_ending: LineEnding,
}

#[derive(Serialize, Deserialize)]
struct Description {
    version: u32,
    revision: u64,
    reason: Reason,
    encoding: String,
    bom: bool,
    line_ending: String,
    checksum: String,
}

/// The place in the order versions were handed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Order {
    nanos: u64,
    number: u64,
}

impl Order {
    fn name(self) -> String {
        format!("{:020}-{:012x}", self.nanos, self.number)
    }

    fn of_name(name: &str) -> Option<Order> {
        let (nanos, number) = name.split_once('-')?;
        Some(Order {
            nanos: nanos.parse().ok()?,
            number: u64::from_str_radix(number, 16).ok()?,
        })
    }

    fn time(self) -> SystemTime {
        UNIX_EPOCH + Duration::from_nanos(self.nanos)
    }
}

struct Inner {
    dir: PathBuf,
    sealer: Option<Arc<dyn Sealer>>,
    /// The last order handed out, which the next one never sorts before, whatever the clock says.
    handed: Mutex<Order>,
    /// The newest order written for each file, which an older one handed in late may not overtake.
    written: Mutex<HashMap<PathBuf, Order>>,
}

/// The folder of the local history and what seals it, if anything; clones share the order of writes.
#[derive(Clone)]
pub struct History {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for History {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("History")
            .field("dir", &self.inner.dir)
            .field("sealed", &self.inner.sealer.is_some())
            .finish()
    }
}

impl History {
    /// Versions in `dir` as plain files.
    pub fn new(dir: PathBuf) -> History {
        History::with(dir, None)
    }

    /// Versions in `dir`, each file sealed by `sealer`.
    pub fn sealed(dir: PathBuf, sealer: Arc<dyn Sealer>) -> History {
        History::with(dir, Some(sealer))
    }

    /// Versions in the app's data folder as plain files, `history/` under `ide_core::paths::data_dir()`; the versions
    /// past their age go on the upkeep lane.
    pub fn in_data_dir() -> History {
        let history = History::new(ide_core::paths::data_dir().join("history"));
        history.sweep();
        history
    }

    /// Removes the versions of every file that are past their age, then the oldest beyond the total, on the upkeep
    /// lane.
    pub fn sweep(&self) {
        let history = self.clone();
        let queued = ide_core::lane::UPKEEP.try_run(move || {
            if let Err(error) = history.prune_all(SystemTime::now()) {
                ide_core::diag::report("cleaning up the local history", error.to_string());
            }
        });
        if let Err(why) = queued {
            ide_core::diag::report("cleaning up the local history", format!("{why:?}"));
        }
    }

    fn prune_all(&self, now: SystemTime) -> io::Result<()> {
        ide_core::main_guard::blocking("cleaning up the local history");
        for entry in read_dir_or_empty(&self.inner.dir)? {
            let folder = entry?.path();
            if folder.is_dir() {
                self.prune_file(&folder, now)?;
            }
        }
        self.prune_total(TOTAL_BYTES)
    }

    fn with(dir: PathBuf, sealer: Option<Arc<dyn Sealer>>) -> History {
        History {
            inner: Arc::new(Inner {
                dir,
                sealer,
                handed: Mutex::new(Order { nanos: 0, number: 0 }),
                written: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Keeps `version` on the upkeep lane, behind every version handed in before; nothing for a file without history.
    /// A full lane drops the version rather than hold the caller.
    pub fn record(&self, version: Version) {
        if !version.is_kept() {
            return;
        }
        let order = self.next_order();
        let history = self.clone();
        let queued = ide_core::lane::UPKEEP.try_run(move || {
            if let Err(error) = history.write(order, &version) {
                ide_core::diag::report("keeping a version of a file", error.to_string());
            }
        });
        if let Err(why) = queued {
            ide_core::diag::report("keeping a version of a file", format!("{why:?}"));
        }
    }

    fn next_order(&self) -> Order {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX));
        let mut last = self
            .inner
            .handed
            .lock_repairing("the order of local history versions", |_| {});
        *last = Order {
            nanos: now.max(last.nanos),
            number: last.number + 1,
        };
        *last
    }

    fn folder(&self, path: &Path) -> PathBuf {
        let key = Checksum::of(path.as_os_str().as_encoded_bytes()).hex();
        self.inner.dir.join(&key[..32])
    }

    fn seal(&self, file: &Path, plain: &[u8]) -> io::Result<()> {
        match &self.inner.sealer {
            Some(sealer) => disk::write(file, &sealer.seal(plain)?)?,
            None => disk::write(file, plain)?,
        };
        Ok(())
    }

    fn open(&self, file: &Path) -> io::Result<Vec<u8>> {
        let bytes = fs::read(file)?;
        match &self.inner.sealer {
            Some(sealer) => sealer
                .open(&bytes)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            None => Ok(bytes),
        }
    }

    /// Writes `version` as the one handed in at `order`, unless a later one of its file is already written or it
    /// holds what the newest one does; whether it was written. Older versions beyond the limits go.
    fn write(&self, order: Order, version: &Version) -> io::Result<bool> {
        ide_core::main_guard::blocking("keeping a version of a file");
        {
            let mut written = self.inner.written.lock_or_reset("the newest local history versions");
            if written
                .get(&version.path)
                .is_some_and(|newest| newest.number > order.number)
            {
                return Ok(false);
            }
            written.insert(version.path.clone(), order);
        }
        let folder = self.folder(&version.path);
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
        let text = version.text.to_string();
        let description = Description {
            version: FORMAT_VERSION,
            revision: version.revision.get(),
            reason: version.reason,
            encoding: version
                .charset
                .map_or_else(|| encoding_name(version.format.encoding), Charset::name)
                .to_string(),
            bom: version.format.bom && version.charset.is_none(),
            line_ending: ending_name(LineEndings::of(&version.text).dominant).to_string(),
            checksum: Checksum::of(text.as_bytes()).hex(),
        };
        let newest = self.descriptions(&folder)?.pop();
        if newest.is_some_and(|(_, newest)| newest.holds_the_same(&description)) {
            return Ok(false);
        }
        let name = order.name();
        self.seal(&folder.join(format!("{name}.{TEXT}")), text.as_bytes())?;
        let json = serde_json::to_vec(&description).map_err(io::Error::other)?;
        self.seal(&folder.join(format!("{name}.{DESCRIPTION}")), &json)?;
        self.prune_file(&folder, SystemTime::now())?;
        self.prune_total(TOTAL_BYTES)?;
        Ok(true)
    }

    /// The descriptions in `folder`, oldest first, with their order; unreadable ones are left out.
    fn descriptions(&self, folder: &Path) -> io::Result<Vec<(Order, Description)>> {
        let mut found: Vec<(Order, Description)> = names(folder)?
            .into_iter()
            .filter_map(|order| {
                let json = self
                    .open(&folder.join(format!("{}.{DESCRIPTION}", order.name())))
                    .ok()?;
                let description: Description = serde_json::from_slice(&json).ok()?;
                (description.version <= FORMAT_VERSION).then_some((order, description))
            })
            .collect();
        found.sort_by_key(|(order, _)| *order);
        Ok(found)
    }

    /// Removes the versions of `folder` beyond the newest `VERSIONS_PER_FILE` and those older than `KEPT_FOR` at `now`.
    fn prune_file(&self, folder: &Path, now: SystemTime) -> io::Result<()> {
        let orders = names(folder)?;
        let surplus = orders.len().saturating_sub(VERSIONS_PER_FILE);
        for (at, order) in orders.iter().enumerate() {
            if at < surplus || expired(*order, now) {
                remove(folder, *order)?;
            }
        }
        Ok(())
    }

    /// Removes the oldest versions of all files until they take at most `most` bytes together.
    fn prune_total(&self, most: u64) -> io::Result<()> {
        let mut all = Vec::new();
        let mut total = 0u64;
        for entry in read_dir_or_empty(&self.inner.dir)? {
            let folder = entry?.path();
            if !folder.is_dir() {
                continue;
            }
            for order in names(&folder)? {
                let size = [DESCRIPTION, TEXT]
                    .iter()
                    .filter_map(|kind| fs::metadata(folder.join(format!("{}.{kind}", order.name()))).ok())
                    .map(|meta| meta.len())
                    .sum::<u64>();
                total = total.saturating_add(size);
                all.push((order, folder.clone(), size));
            }
        }
        all.sort_by_key(|(order, _, _)| *order);
        for (order, folder, size) in all {
            if total <= most {
                break;
            }
            remove(&folder, order)?;
            total = total.saturating_sub(size);
        }
        Ok(())
    }

    /// The kept versions of the file at `path`, newest first; those past their age are removed first.
    pub fn versions(&self, path: &Path) -> io::Result<Vec<Entry>> {
        ide_core::main_guard::blocking("listing the local history");
        let folder = self.folder(path);
        let now = SystemTime::now();
        self.prune_file(&folder, now)?;
        let mut entries: Vec<Entry> = self
            .descriptions(&folder)?
            .into_iter()
            .filter(|(order, _)| !expired(*order, now))
            .map(|(order, description)| Entry {
                id: EntryId(order.name()),
                kept: order.time(),
                reason: description.reason,
                revision: Revision::new(description.revision),
            })
            .collect();
        entries.reverse();
        Ok(entries)
    }

    /// The version `id` of the file at `path`.
    pub fn read(&self, path: &Path, id: &EntryId) -> io::Result<Kept> {
        ide_core::main_guard::blocking("reading the local history");
        let folder = self.folder(path);
        let json = self.open(&folder.join(format!("{}.{DESCRIPTION}", id.0)))?;
        let description: Description =
            serde_json::from_slice(&json).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let text = String::from_utf8(self.open(&folder.join(format!("{}.{TEXT}", id.0)))?)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        Ok(Kept {
            text,
            encoding: description.encoding,
            bom: description.bom,
            line_ending: ending_named(&description.line_ending),
        })
    }
}

impl Description {
    /// Whether a version described so would keep nothing `other` does not: the same text in the same format.
    fn holds_the_same(&self, other: &Description) -> bool {
        self.checksum == other.checksum
            && self.encoding == other.encoding
            && self.bom == other.bom
            && self.line_ending == other.line_ending
    }
}

/// Whether the version kept at `order` is past its age at `now`.
fn expired(order: Order, now: SystemTime) -> bool {
    now.duration_since(order.time()).is_ok_and(|age| age > KEPT_FOR)
}

/// The orders of the versions in `folder` by their descriptions' names, oldest first.
fn names(folder: &Path) -> io::Result<Vec<Order>> {
    let mut orders: Vec<Order> = read_dir_or_empty(folder)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|kind| kind.to_str()) != Some(DESCRIPTION) {
                return None;
            }
            Order::of_name(path.file_stem()?.to_str()?)
        })
        .collect();
    orders.sort();
    Ok(orders)
}

fn read_dir_or_empty(folder: &Path) -> io::Result<Box<dyn Iterator<Item = io::Result<fs::DirEntry>>>> {
    match fs::read_dir(folder) {
        Ok(entries) => Ok(Box::new(entries)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Box::new(std::iter::empty())),
        Err(error) => Err(error),
    }
}

fn remove(folder: &Path, order: Order) -> io::Result<()> {
    for kind in [DESCRIPTION, TEXT] {
        match fs::remove_file(folder.join(format!("{}.{kind}", order.name()))) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn encoding_name(encoding: Encoding) -> &'static str {
    match encoding {
        Encoding::Utf8 => "utf-8",
        Encoding::Utf16Le => "utf-16le",
        Encoding::Utf16Be => "utf-16be",
    }
}

fn ending_name(ending: LineEnding) -> &'static str {
    match ending {
        LineEnding::Lf => "lf",
        LineEnding::Crlf => "crlf",
        LineEnding::Cr => "cr",
    }
}

fn ending_named(name: &str) -> LineEnding {
    match name {
        "crlf" => LineEnding::Crlf,
        "cr" => LineEnding::Cr,
        _ => LineEnding::Lf,
    }
}

#[cfg(test)]
mod tests;
