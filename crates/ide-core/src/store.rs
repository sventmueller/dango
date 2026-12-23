//! A JSON object in a file, with a version number, replaced as a whole so a crash leaves the old file or the new one.
//! Every store of a file shares one snapshot of it, which a write replaces at once; a store written behind hands the
//! write to the upkeep lane, so the main thread never waits for the flush, not even when that lane is full. Below a
//! folder the app watches, the snapshot stands without a `stat` until the watcher reports a change from outside;
//! elsewhere each load asks the file's stamp. A store written in place shows its change to the other stores of the file
//! only once it is on disk; until then they see what the file held before.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value};
use splat_i18n::{t, tf};

use crate::explain::Explain;
use crate::lane::Lane;
use crate::stamp::Stamp;
use crate::sync::LockIgnoringPoison;

pub const VERSION_FIELD: &str = "version";

/// Held while a file is written, so two writers of one file never interleave.
static WRITING: Mutex<()> = Mutex::new(());

/// Held while a store reads what a file holds, changes it and puts the result in place as the file's snapshot.
static CHANGING: Mutex<()> = Mutex::new(());

/// The files read or written so far, as the app knows them: the main thread asks for the settings on every caret rest
/// and every language server event, and the snapshot answers instead of a read, a parse and a copy.
static FILES: Mutex<Files> = Mutex::new(Files {
    entries: BTreeMap::new(),
    watched: Vec::new(),
});

struct Files {
    entries: BTreeMap<PathBuf, Entry>,
    /// The folders whose changes from outside a watcher reports, once for each watcher.
    watched: Vec<PathBuf>,
}

impl Files {
    fn watched(&self, path: &Path) -> bool {
        self.watched.iter().any(|root| path.starts_with(root))
    }
}

/// Turns an object of one version into the next.
pub type Migration = fn(&mut Map<String, Value>);

/// What a file holds, shared by every store of it.
#[derive(Debug)]
struct Values {
    values: Map<String, Value>,
    /// Why the file stays as it is: written by a newer version, whose fields this one would drop, or not readable as
    /// an object, which the user may be in the middle of editing.
    locked: Option<Locked>,
}

/// A file as the app knows it.
struct Entry {
    /// What the stores of the file see.
    values: Arc<Values>,
    /// What a write in place is putting on disk, published as `values` once it is there.
    pending: Option<Arc<Values>>,
    /// The file's stamp when `values` were read or last written; `None` until it is known.
    stamp: Option<Stamp>,
    /// How many changes were made, and how many of them are on disk.
    changed: u64,
    written: u64,
    /// A write of the file waits for its lane.
    scheduled: bool,
}

impl Entry {
    fn read(values: Arc<Values>, stamp: Option<Stamp>) -> Entry {
        Entry {
            values,
            pending: None,
            stamp,
            changed: 0,
            written: 0,
            scheduled: false,
        }
    }

    /// Whether the snapshot holds changes the file does not have yet, so it wins over the file.
    fn unwritten(&self) -> bool {
        self.written < self.changed
    }

    /// Whether the snapshot wins over the file: it holds changes the file lacks, or a write of the file is under way.
    fn held(&self) -> bool {
        self.unwritten() || self.pending.is_some()
    }
}

fn with_files<R>(f: impl FnOnce(&mut BTreeMap<PathBuf, Entry>) -> R) -> R {
    f(&mut FILES.lock_ignoring_poison().entries)
}

/// From now on until [`unwatch`], a watcher reports the changes from outside below `root` through
/// [`changed_outside`], so loads of a file there trust its snapshot. What was known there is read again once, as it
/// may have changed before the watcher started.
pub(crate) fn watch(root: &Path) {
    let mut files = FILES.lock_ignoring_poison();
    files
        .entries
        .retain(|path, entry| entry.held() || !path.starts_with(root));
    files.watched.push(root.to_path_buf());
}

/// The watcher of `root` that [`watch`] announced stopped.
pub(crate) fn unwatch(root: &Path) {
    let mut files = FILES.lock_ignoring_poison();
    if let Some(at) = files.watched.iter().position(|watched| watched == root) {
        files.watched.swap_remove(at);
    }
}

/// Forgets the snapshots of the files at or below `paths`, which changed from outside, unless they hold changes not
/// written yet or the file still has the stamp it was read or written with, as after the app's own write. On the
/// watcher's thread, which may look at the files.
pub(crate) fn changed_outside(paths: &[&Path]) {
    let known: Vec<(PathBuf, Option<Stamp>)> = with_files(|files| {
        files
            .iter()
            .filter(|(path, entry)| !entry.held() && paths.iter().any(|changed| path.starts_with(changed)))
            .map(|(path, entry)| (path.clone(), entry.stamp))
            .collect()
    });
    for (path, stamp) in known {
        let now = Stamp::of(&path);
        if now.is_some() && now == stamp {
            continue;
        }
        with_files(|files| {
            if files
                .get(&path)
                .is_some_and(|entry| !entry.held() && entry.stamp == stamp)
            {
                files.remove(&path);
            }
        });
    }
}

/// A versioned JSON object read from and written to one file.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
    values: Arc<Values>,
    /// Where a change is written after it returned, for a store written behind.
    behind: Option<Behind>,
}

/// What writes the changes of a store written behind.
#[derive(Debug, Clone)]
enum Behind {
    Lane(&'static Lane),
    /// A test's run queue and timers, whose lane refuses as often as the counter says.
    #[cfg(test)]
    Test {
        cx: crate::testing::Deterministic,
        refusals: Arc<std::sync::atomic::AtomicU32>,
    },
}

impl Behind {
    /// Hands `job` over; whether it was taken.
    fn try_run(&self, job: impl FnOnce() + Send + 'static) -> bool {
        match self {
            Behind::Lane(lane) => lane.try_run(job).is_ok(),
            #[cfg(test)]
            Behind::Test { cx, refusals } => {
                use std::sync::atomic::Ordering;
                let refused = refusals
                    .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                    .is_ok();
                if !refused {
                    cx.spawn(job);
                }
                !refused
            }
        }
    }

    fn after(&self, delay: Duration, job: impl FnOnce() + Send + 'static) {
        match self {
            Behind::Lane(_) => crate::timer::after(delay, job),
            #[cfg(test)]
            Behind::Test { cx, .. } => cx.after(delay, job),
        }
    }
}

/// Why a settings or state file is not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locked {
    /// Written by a newer version of the app.
    Newer,
    /// Not a JSON object.
    Damaged,
    /// There, but not readable, such as without permission or on a failing disk.
    Unreadable,
}

impl Explain for Locked {
    fn explain(&self) -> String {
        match self {
            Locked::Damaged => t("Die Datei ist beschädigt und bleibt unverändert, bis du sie reparierst."),
            Locked::Newer => t("Die Datei stammt von einer neueren Version und bleibt unverändert."),
            Locked::Unreadable => t("Die Datei lässt sich nicht lesen und bleibt unverändert."),
        }
        .to_string()
    }
}

/// The change of a file that stays as it is, inside the `io::Error` a refused write gives.
#[derive(Debug)]
pub(crate) struct StaysLocked {
    path: PathBuf,
    locked: Locked,
}

impl std::fmt::Display for StaysLocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} stays as it is: {:?}", self.path.display(), self.locked)
    }
}

impl std::error::Error for StaysLocked {}

impl Explain for StaysLocked {
    fn explain(&self) -> String {
        tf("{}: {}", &[&self.path.display().to_string(), &self.locked.explain()])
    }
}

/// Whether every change made by a store written behind is on disk.
pub(crate) fn all_written() -> bool {
    with_files(|files| files.values().all(|entry| !entry.unwritten()))
}

impl Store {
    /// The object in `path` brought to the version `migrations` lead to; empty if the file is missing or unreadable.
    pub fn load(path: PathBuf, migrations: &[Migration]) -> Store {
        let values = current(&path, migrations);
        Store {
            path,
            values,
            behind: None,
        }
    }

    /// `load`, whose changes are written on the upkeep lane: they show in every store of the file at once, a locked
    /// file still refuses them at once, and a failed write is reported.
    pub fn load_behind(path: PathBuf, migrations: &[Migration]) -> Store {
        Store::load_behind_on(path, migrations, Behind::Lane(&crate::lane::UPKEEP))
    }

    fn load_behind_on(path: PathBuf, migrations: &[Migration], behind: Behind) -> Store {
        Store {
            behind: Some(behind),
            ..Store::load(path, migrations)
        }
    }

    fn read(path: &Path, migrations: &[Migration]) -> Values {
        let (values, problem) = match std::fs::read(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Map::new(), None),
            Err(_) => (Map::new(), Some(Locked::Unreadable)),
            Ok(bytes) if crate::atomic_write::is_torn(&bytes) => (Map::new(), None),
            Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(Value::Object(map)) => (map, None),
                _ => (Map::new(), Some(Locked::Damaged)),
            },
        };
        let current = current_version(migrations);
        let found = values.get(VERSION_FIELD).and_then(Value::as_u64).unwrap_or(current);
        let locked = if problem.is_some() {
            problem
        } else if found > current {
            Some(Locked::Newer)
        } else {
            None
        };
        let mut read = Values { values, locked };
        if read.locked.is_none() {
            migrate(&mut read.values, found, migrations);
        }
        read
    }

    pub fn locked(&self) -> Option<Locked> {
        self.values.locked
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn values(&self) -> &Map<String, Value> {
        &self.values.values
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.values.get(name)
    }

    /// Sets `name` and writes the file.
    pub fn set(&mut self, name: &str, value: Value, migrations: &[Migration]) -> io::Result<()> {
        self.update(migrations, |values| {
            values.insert(name.to_string(), value.clone());
        })
    }

    /// Takes `name` out and writes the file, so that it falls back to its default.
    pub fn remove(&mut self, name: &str, migrations: &[Migration]) -> io::Result<()> {
        self.update(migrations, |values| {
            values.remove(name);
        })
    }

    /// Makes `change` to what the file holds now, so that a write from another place of the app between this
    /// store's load and now is kept, and writes it: here, or on its lane for a store written behind.
    fn update(&mut self, migrations: &[Migration], change: impl Fn(&mut Map<String, Value>)) -> io::Result<()> {
        self.update_writing(migrations, change, |path, values| {
            crate::atomic_write::write_json(path, values)
        })
    }

    /// `update`, whose write in place goes through `write`.
    fn update_writing(
        &mut self,
        migrations: &[Migration],
        change: impl Fn(&mut Map<String, Value>),
        write: impl FnOnce(&Path, &Map<String, Value>) -> io::Result<()>,
    ) -> io::Result<()> {
        if let Some(behind) = &self.behind {
            self.values = self.change_behind(migrations, &change)?;
            schedule(&self.path, behind);
            return Ok(());
        }
        let _writing = WRITING.lock_ignoring_poison();
        let pending = self.stage(migrations, &change)?;
        let written = write(&self.path, &pending.values);
        if let Some(values) = settle(&self.path, written.is_ok()) {
            self.values = values;
        }
        written
    }

    /// `base` with `change` made, unless the file stays as it is.
    fn changed(
        &self,
        base: &Values,
        migrations: &[Migration],
        change: &dyn Fn(&mut Map<String, Value>),
    ) -> io::Result<Arc<Values>> {
        if let Some(locked) = base.locked.or(self.values.locked) {
            return Err(io::Error::other(StaysLocked {
                path: self.path.clone(),
                locked,
            }));
        }
        Ok(Arc::new(with_change(&base.values, migrations, change)))
    }

    /// Puts the change in place as the file's snapshot at once; a write behind follows.
    fn change_behind(
        &self,
        migrations: &[Migration],
        change: &dyn Fn(&mut Map<String, Value>),
    ) -> io::Result<Arc<Values>> {
        let _changing = CHANGING.lock_ignoring_poison();
        let fresh = current(&self.path, migrations);
        let values = self.changed(&fresh, migrations, change)?;
        with_files(|files| {
            let entry = files
                .entry(self.path.clone())
                .or_insert_with(|| Entry::read(values.clone(), None));
            entry.values = values.clone();
            entry.changed += 1;
            // A write in place under way publishes its values once on disk, so they take this change as well.
            if let Some(pending) = &mut entry.pending {
                *pending = Arc::new(with_change(&pending.values, migrations, change));
            }
        });
        Ok(values)
    }

    /// Notes the change as the file's pending values, which the other stores of the file do not see yet.
    fn stage(&self, migrations: &[Migration], change: &dyn Fn(&mut Map<String, Value>)) -> io::Result<Arc<Values>> {
        let _changing = CHANGING.lock_ignoring_poison();
        let fresh = current(&self.path, migrations);
        let values = self.changed(&fresh, migrations, change)?;
        with_files(|files| {
            files
                .entry(self.path.clone())
                .or_insert_with(|| Entry::read(fresh.clone(), None))
                .pending = Some(values.clone());
        });
        Ok(values)
    }
}

fn with_change(
    base: &Map<String, Value>,
    migrations: &[Migration],
    change: &dyn Fn(&mut Map<String, Value>),
) -> Values {
    let mut values = base.clone();
    change(&mut values);
    values.insert(VERSION_FIELD.to_string(), Value::from(current_version(migrations)));
    Values { values, locked: None }
}

/// Ends the write in place of `path`: publishes its pending values if they reached the disk and returns them, else
/// drops them, so the stores of the file keep what it held before.
fn settle(path: &Path, written: bool) -> Option<Arc<Values>> {
    let _changing = CHANGING.lock_ignoring_poison();
    let mut files = FILES.lock_ignoring_poison();
    let entry = files.entries.get_mut(path)?;
    let pending = entry.pending.take();
    if !written {
        // The app then knows the file as it is on disk again, unless a change behind is still to be written.
        if !entry.unwritten() {
            files.entries.remove(path);
        }
        return None;
    }
    if let Some(values) = pending {
        entry.values = values;
    }
    if !entry.unwritten() {
        entry.stamp = Stamp::of(path);
    }
    Some(entry.values.clone())
}

/// What `path` holds now: the snapshot while it has changes the file lacks, is watched or the file kept its stamp,
/// else the file read again.
fn current(path: &Path, migrations: &[Migration]) -> Arc<Values> {
    let known = {
        let files = FILES.lock_ignoring_poison();
        let watched = files.watched(path);
        files
            .entries
            .get(path)
            .filter(|entry| entry.held() || watched)
            .map(|entry| entry.values.clone())
    };
    if let Some(values) = known {
        return values;
    }
    let stamp = Stamp::of(path);
    let kept = with_files(|files| {
        files
            .get(path)
            .filter(|entry| entry.held() || (stamp.is_some() && entry.stamp == stamp))
            .map(|entry| entry.values.clone())
    });
    if let Some(values) = kept {
        return values;
    }
    let read = Arc::new(Store::read(path, migrations));
    let unchanged = Stamp::of(path) == stamp;
    let mut files = FILES.lock_ignoring_poison();
    // A file that changed while it was read is not kept, so the next question reads it again; a missing one only where
    // the watcher reports its creation.
    let keep = unchanged && (stamp.is_some() || files.watched(path));
    match files.entries.get_mut(path) {
        Some(entry) if entry.held() => entry.values.clone(),
        Some(entry) if keep => {
            entry.values = read.clone();
            entry.stamp = stamp;
            read
        }
        None if keep => {
            files
                .entries
                .insert(path.to_path_buf(), Entry::read(read.clone(), stamp));
            read
        }
        _ => read,
    }
}

/// Writes `path`'s snapshot if it has changes the file lacks, for a store written behind; the caller holds `WRITING`.
fn write_out(path: &Path) -> io::Result<()> {
    let pending = with_files(|files| {
        files
            .get(path)
            .filter(|entry| entry.unwritten())
            .map(|entry| (entry.values.clone(), entry.changed))
    });
    let Some((values, changed)) = pending else {
        return Ok(());
    };
    let result = crate::atomic_write::write_json(path, &values.values);
    with_files(|files| match &result {
        Ok(()) => {
            if let Some(entry) = files.get_mut(path) {
                entry.written = entry.written.max(changed);
                if !entry.unwritten() {
                    entry.stamp = Stamp::of(path);
                }
            }
        }
        // The app then knows the file as it is on disk again, unless a later change is still to be written.
        Err(_) => {
            if files.get(path).is_some_and(|entry| entry.changed == changed) {
                files.remove(path);
            }
        }
    });
    result
}

/// How long a write behind that its lane refused waits before it asks again.
const RETRY: Duration = Duration::from_millis(50);

/// How often a write behind asks a lane that keeps refusing, about 30 s, before the timer thread writes it itself.
const TRIES: u32 = 600;

/// Has `behind` write `path`'s snapshot, unless a write of it waits already; never here, as the caller may be a UI
/// callback and the disk may be slow.
fn schedule(path: &Path, behind: &Behind) {
    let first = with_files(|files| {
        files
            .get_mut(path)
            .is_some_and(|entry| !std::mem::replace(&mut entry.scheduled, true))
    });
    if !first {
        return;
    }
    offer(path.to_path_buf(), behind.clone(), 0);
}

/// Hands the write of `path` to `behind`, or asks again later from the timer thread; the snapshot written then holds
/// every change made meanwhile.
fn offer(path: PathBuf, behind: Behind, tries: u32) {
    let queued = path.clone();
    if behind.try_run(move || write_behind(&queued)) {
        return;
    }
    if tries >= TRIES {
        write_behind(&path);
        return;
    }
    let again = behind.clone();
    behind.after(RETRY, move || offer(path, again, tries + 1));
}

fn write_behind(path: &Path) {
    with_files(|files| {
        if let Some(entry) = files.get_mut(path) {
            entry.scheduled = false;
        }
    });
    let _writing = WRITING.lock_ignoring_poison();
    let snapshot = with_files(|files| files.get(path).map(|entry| entry.values.clone()));
    if let Err(error) = write_out(path) {
        crate::diag::report(&format!("writing {}", path.display()), &error);
        let lost = snapshot.map_or_else(Vec::new, |values| lost(&values.values, path));
        crate::settings::unwritten(path, &lost, &error);
    }
}

/// The names whose value in `values`, which did not reach the file at `path`, differs from what the file holds.
fn lost(values: &Map<String, Value>, path: &Path) -> Vec<String> {
    let kept = Store::read(path, &[]).values;
    values
        .keys()
        .chain(kept.keys())
        .filter(|name| *name != VERSION_FIELD && values.get(*name) != kept.get(*name))
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn current_version(migrations: &[Migration]) -> u64 {
    1 + migrations.len() as u64
}

/// Brings `values` of version `found` to the version `migrations` lead to.
pub(crate) fn migrate_from(values: &mut Map<String, Value>, found: u64, migrations: &[Migration]) {
    migrate(values, found, migrations);
}

/// Applies the migrations from `found` on; `migrations[n]` turns version `n + 1` into `n + 2`.
fn migrate(values: &mut Map<String, Value>, found: u64, migrations: &[Migration]) {
    let from = usize::try_from(found.saturating_sub(1)).unwrap_or(usize::MAX);
    for migration in migrations.iter().skip(from) {
        migration(values);
    }
}

#[cfg(test)]
pub(crate) mod tests;
