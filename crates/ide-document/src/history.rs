//! The local history of files (E347): a version of a file after each save and before a change from outside replaces
//! an editor's clean text, with its encoding, byte order mark and line endings. Each version is a description and a
//! text, sealed like the copies of `recovery` where a [`Sealer`] is given, in a folder per file named by a hash of its
//! path; no path is written, so none lies on disk in plain text.
//!
//! Versions are written one after the other on a worker, in the order they were handed in: an older one never
//! overtakes a newer one of the same file.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_core::LockRepairing;
use ide_core::diag::unless_missing;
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
const VERSIONS_PER_FILE: usize = 50;
/// How long a version is kept.
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// How long automatically saved versions give way to the next one, counted from the first of them, so that pauses in the
/// typing do not use up the versions of a file and long typing still leaves one behind now and then.
const AUTOMATIC_FOR: Duration = Duration::from_secs(5 * 60);
/// The most all versions of all files take together; beyond it the oldest go until a tenth of it is free again.
const TOTAL_BYTES: u64 = 200 << 20;
/// The file in the history's folder that grows by a byte before and after each change of a version, which tells one
/// process that another changed something, without a look at every version.
const CHANGES: &str = "changes";

const DESCRIPTION: &str = "json";
const TEXT: &str = "text";
const FORMAT_VERSION: u32 = 1;

/// Why a version was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    Saved,
    /// The editor held it, unchanged, before a change from outside replaced it.
    Replaced,
}

#[derive(Debug, Clone)]
pub struct Version {
    pub(crate) path: PathBuf,
    pub(crate) text: Text,
    pub(crate) format: FileFormat,
    pub(crate) charset: Option<Charset>,
    pub(crate) revision: Revision,
    /// The file is in the copy of a remote workspace, which keeps no history.
    pub(crate) copy: bool,
    pub(crate) reason: Reason,
    /// The editor saved it on its own, not the user.
    pub(crate) automatic: bool,
}

impl Version {
    /// The version as one the editor saved on its own, which the next such one replaces for a while.
    #[must_use]
    pub fn automatic(self) -> Version {
        Version {
            automatic: true,
            ..self
        }
    }

    /// Whether the file gets a history: not a remote workspace's copy, and at most `LARGEST_FILE` long.
    pub fn is_kept(&self) -> bool {
        !self.copy && self.text.len_bytes() <= LARGEST_FILE
    }
}

impl Saved {
    /// What the file now holds, for its local history.
    pub fn version(&self) -> Version {
        Version {
            path: self.path.clone(),
            text: self.text.clone(),
            format: self.format,
            charset: self.charset,
            revision: self.revision,
            copy: self.copy,
            reason: Reason::Saved,
            automatic: false,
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
            automatic: false,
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
    pub kept: SystemTime,
    pub reason: Reason,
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
    /// When the first of the automatic versions was handed in that this one stands for, in nanoseconds since 1970;
    /// `None` for one the user saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    automatic_since: Option<u64>,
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
    /// Held while versions are written or removed.
    total: Mutex<Total>,
}

/// What all versions take together, as this process knows it.
#[derive(Debug, Default)]
struct Total {
    /// `None` until they were counted, and after a change that failed halfway.
    bytes: Option<u64>,
    /// How long the file `CHANGES` is as long as no other process changed a version.
    changes: u64,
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
        let folders = self.folders()?;
        if folders.is_empty() {
            return Ok(());
        }
        self.change(|total| {
            for folder in folders {
                self.prune_file(total, &folder, &names(&folder)?, now)?;
            }
            // Counted anew, so that whatever this process missed is known from here on.
            total.bytes = Some(self.sizes()?.iter().map(|(_, _, size)| size).sum());
            self.prune_total(total, TOTAL_BYTES)
        })
    }

    fn folders(&self) -> io::Result<Vec<PathBuf>> {
        let entries = read_dir_or_empty(&self.inner.dir)?.map(|entry| Ok(entry?.path()));
        entries
            .filter(|folder| folder.as_ref().map_or(true, |folder| folder.is_dir()))
            .collect()
    }

    /// Runs `work`, which writes or removes versions, with what all of them take, counted first where that is not
    /// known or another process changed some.
    fn change<T>(&self, work: impl FnOnce(&mut Total) -> io::Result<T>) -> io::Result<T> {
        let mut total = self
            .inner
            .total
            .lock_repairing("the size of the local history", |total| total.bytes = None);
        let changes = fs::metadata(self.inner.dir.join(CHANGES)).map_or(0, |meta| meta.len());
        if total.bytes.is_none() || changes != total.changes {
            total.changes = changes;
            total.bytes = Some(self.sizes()?.iter().map(|(_, _, size)| size).sum());
        }
        let done = self
            .note_change(&mut total)
            .and_then(|()| work(&mut total))
            .and_then(|done| self.note_change(&mut total).map(|()| done));
        if done.is_err() {
            total.bytes = None;
        }
        done
    }

    fn note_change(&self, total: &mut Total) -> io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.inner.dir)?;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(self.inner.dir.join(CHANGES))?;
        file.write_all(b".")?;
        total.changes += 1;
        Ok(())
    }

    fn with(dir: PathBuf, sealer: Option<Arc<dyn Sealer>>) -> History {
        History {
            inner: Arc::new(Inner {
                dir,
                sealer,
                handed: Mutex::new(Order { nanos: 0, number: 0 }),
                written: Mutex::new(HashMap::new()),
                total: Mutex::default(),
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

    /// Writes `plain`, sealed where the history is, as `file`; how many bytes that took.
    fn seal(&self, file: &Path, plain: &[u8]) -> io::Result<u64> {
        let sealed = match &self.inner.sealer {
            Some(sealer) => &sealer.seal(plain)?,
            None => plain,
        };
        disk::write(file, sealed)?;
        Ok(sealed.len() as u64)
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
    /// holds what the newest one does; whether it was written. It takes the place of an automatic one that gives way
    /// to it, and older versions beyond the limits go.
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
        let mut description = Description {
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
            automatic_since: version.automatic.then_some(order.nanos),
        };
        let mut orders = names(&folder)?;
        let newest = orders
            .iter()
            .rev()
            .find_map(|order| Some((*order, self.description(&folder, *order)?)));
        let mut replaced = None;
        if let Some((kept, newest)) = newest {
            let same = newest.holds_the_same(&description);
            if same && (newest.automatic_since.is_none() || version.automatic) {
                return Ok(false);
            }
            if let Some(since) = newest.automatic_since {
                let recent = Duration::from_nanos(order.nanos.saturating_sub(since)) < AUTOMATIC_FOR;
                if version.automatic && recent {
                    description.automatic_since = Some(since);
                }
                replaced = (same || (version.automatic && recent)).then_some(kept);
            }
        }
        let json = serde_json::to_vec(&description).map_err(io::Error::other)?;
        self.change(|total| {
            let name = order.name();
            let took = self.seal(&folder.join(format!("{name}.{TEXT}")), text.as_bytes())?
                + self.seal(&folder.join(format!("{name}.{DESCRIPTION}")), &json)?;
            total.bytes = total.bytes.map(|bytes| bytes.saturating_add(took));
            if let Some(replaced) = replaced {
                remove_counted(total, &folder, replaced)?;
                orders.retain(|order| *order != replaced);
            }
            orders.push(order);
            orders.sort();
            self.prune_file(total, &folder, &orders, SystemTime::now())?;
            self.prune_total(total, TOTAL_BYTES)
        })?;
        Ok(true)
    }

    /// The description of the version kept at `order` in `folder`; `None` for one of a newer app, for a text a crash
    /// left without one, and for an unreadable one, which is reported.
    fn description(&self, folder: &Path, order: Order) -> Option<Description> {
        let file = folder.join(format!("{}.{DESCRIPTION}", order.name()));
        let read = self
            .open(&file)
            .and_then(|json| Ok(serde_json::from_slice::<Description>(&json)?));
        let description = unless_missing("reading the description of a kept version", &file, read)?;
        (description.version <= FORMAT_VERSION).then_some(description)
    }

    /// Removes those of the versions `orders` of `folder`, oldest first, that are beyond the newest
    /// `VERSIONS_PER_FILE` or older than `KEPT_FOR` at `now`.
    fn prune_file(&self, total: &mut Total, folder: &Path, orders: &[Order], now: SystemTime) -> io::Result<()> {
        let surplus = orders.len().saturating_sub(VERSIONS_PER_FILE);
        for (at, order) in orders.iter().enumerate() {
            if at < surplus || expired(*order, now) {
                remove_counted(total, folder, *order)?;
            }
        }
        Ok(())
    }

    /// Every version of every file with its folder and the bytes it takes.
    fn sizes(&self) -> io::Result<Vec<(Order, PathBuf, u64)>> {
        let mut all = Vec::new();
        for folder in self.folders()? {
            for order in names(&folder)? {
                all.push((order, folder.clone(), size(&folder, order)));
            }
        }
        Ok(all)
    }

    /// Removes the oldest versions of all files once they take more than `most` bytes together, until a tenth of that
    /// is free, so that not each further version looks at all of them.
    fn prune_total(&self, total: &mut Total, most: u64) -> io::Result<()> {
        if total.bytes.is_some_and(|bytes| bytes <= most) {
            return Ok(());
        }
        let mut all = self.sizes()?;
        let mut left: u64 = all.iter().map(|(_, _, size)| size).sum();
        all.sort_by_key(|(order, _, _)| *order);
        if left > most {
            for (order, folder, size) in all {
                if left <= most - most / 10 {
                    break;
                }
                remove(&folder, order)?;
                left = left.saturating_sub(size);
            }
        }
        total.bytes = Some(left);
        Ok(())
    }

    /// The kept versions of the file at `path`, newest first; those past their age are removed first.
    pub fn versions(&self, path: &Path) -> io::Result<Vec<Entry>> {
        ide_core::main_guard::blocking("listing the local history");
        let folder = self.folder(path);
        let now = SystemTime::now();
        let mut orders = names(&folder)?;
        if orders.iter().any(|order| expired(*order, now)) {
            self.change(|total| self.prune_file(total, &folder, &orders, now))?;
            orders.retain(|order| !expired(*order, now));
        }
        let mut entries: Vec<Entry> = orders
            .into_iter()
            .filter_map(|order| Some((order, self.description(&folder, order)?)))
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

fn expired(order: Order, now: SystemTime) -> bool {
    now.duration_since(order.time()).is_ok_and(|age| age > KEPT_FOR)
}

fn size(folder: &Path, order: Order) -> u64 {
    [DESCRIPTION, TEXT]
        .iter()
        .filter_map(|kind| {
            let file = folder.join(format!("{}.{kind}", order.name()));
            unless_missing("counting what the local history takes", &file, fs::metadata(&file))
        })
        .map(|meta| meta.len())
        .sum()
}

/// The orders of the versions in `folder`, oldest first, also of one whose text a crash left without a description.
fn names(folder: &Path) -> io::Result<Vec<Order>> {
    let mut orders = Vec::new();
    for entry in read_dir_or_empty(folder)? {
        orders.extend(order_at(&entry?.path()));
    }
    orders.sort();
    orders.dedup();
    Ok(orders)
}

/// The order of the version the file at `path` belongs to, if it is one of a version.
fn order_at(path: &Path) -> Option<Order> {
    let kind = path.extension()?.to_str()?;
    if ![DESCRIPTION, TEXT].contains(&kind) {
        return None;
    }
    Order::of_name(path.file_stem()?.to_str()?)
}

fn read_dir_or_empty(folder: &Path) -> io::Result<Box<dyn Iterator<Item = io::Result<fs::DirEntry>>>> {
    match fs::read_dir(folder) {
        Ok(entries) => Ok(Box::new(entries)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Box::new(std::iter::empty())),
        Err(error) => Err(error),
    }
}

/// Removes the version kept at `order` in `folder` and takes its bytes off `total`.
fn remove_counted(total: &mut Total, folder: &Path, order: Order) -> io::Result<()> {
    let size = size(folder, order);
    remove(folder, order)?;
    total.bytes = total.bytes.map(|bytes| bytes.saturating_sub(size));
    Ok(())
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
