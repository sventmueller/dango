//! The command history: rows in SQLite for the next start, and the newest of them in memory for the answers. The file
//! is read and written on the disk lane, never on the main thread, which asks the memory only. A command's secrets are
//! masked before it is kept (F180, E17), and the memory holds each distinct line, folder and branch once.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ide_core::lane::DISK;
use ide_core::redact::{MASK, redact};
use ide_core::{LockIgnoringPoison, LockRepairing};
use rusqlite::{Connection, params};

use crate::rank::{Context, Index};

/// The most commands kept in memory, and in the file from one start to the next.
const IN_MEMORY: usize = 50_000;

/// How many of the newest commands the ranking weighs, and of those that followed one command.
const WEIGHED: usize = 20_000;

/// One command as the shell ran it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The command line.
    pub line: String,
    /// The folder it ran in.
    pub folder: PathBuf,
    /// The branch of the folder's repository.
    pub branch: Option<String>,
    /// The command before it in the same session.
    pub previous: Option<String>,
    /// How it ended.
    pub exit_code: Option<i32>,
    /// When it started, in seconds since 1970.
    pub started: u64,
}

impl Entry {
    /// The entry with the secrets of its line and of the command before it masked.
    fn masked(mut self) -> Entry {
        if let Some(line) = masked(&self.line) {
            self.line = line;
        }
        if let Some(previous) = self.previous.as_deref().and_then(masked) {
            self.previous = Some(previous);
        }
        self
    }
}

/// `text` with its secrets masked, if it holds any.
fn masked(text: &str) -> Option<String> {
    match redact(text) {
        Cow::Owned(masked) => Some(masked),
        Cow::Borrowed(_) => None,
    }
}

/// One command as the memory keeps it, its strings shared with every other run that has the same.
#[derive(Debug, Clone)]
pub(crate) struct Run {
    pub(crate) line: Arc<str>,
    pub(crate) folder: Arc<Path>,
    pub(crate) branch: Option<Arc<str>>,
    pub(crate) previous: Option<Arc<str>>,
    pub(crate) exit_code: Option<i32>,
    pub(crate) started: u64,
}

impl Run {
    /// The command it followed, if it ended well, as what comes next is learnt from.
    fn follows(&self) -> Option<&Arc<str>> {
        self.previous
            .as_ref()
            .filter(|_| self.exit_code.is_none_or(|code| code == 0))
    }

    fn entry(&self) -> Entry {
        Entry {
            line: self.line.to_string(),
            folder: self.folder.to_path_buf(),
            branch: self.branch.as_deref().map(str::to_string),
            previous: self.previous.as_deref().map(str::to_string),
            exit_code: self.exit_code,
            started: self.started,
        }
    }
}

/// Each distinct value the memory holds, once, shared by every run that has it.
#[derive(Debug)]
struct Pool<T: ?Sized>(HashSet<Arc<T>>);

impl<T: ?Sized + Eq + Hash> Pool<T>
where
    for<'a> Arc<T>: From<&'a T>,
{
    fn new() -> Pool<T> {
        Pool(HashSet::new())
    }

    fn share(&mut self, value: &T) -> Arc<T> {
        if let Some(kept) = self.0.get(value) {
            return Arc::clone(kept);
        }
        let kept = Arc::from(value);
        self.0.insert(Arc::clone(&kept));
        kept
    }

    /// Lets go of `value`, and of the pool's own share once nothing else holds it.
    fn release(&mut self, value: Arc<T>) {
        // The pool's share and `value` itself.
        if Arc::strong_count(&value) == 2 {
            self.0.remove(&*value);
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.0.len()
    }
}

/// The history of every session.
#[derive(Debug)]
pub struct History {
    memory: Arc<Mutex<Memory>>,
    store: Option<Arc<Store>>,
}

fn lock(memory: &Mutex<Memory>) -> MutexGuard<'_, Memory> {
    memory.lock_repairing("command history", |memory| *memory = memory.rebuilt())
}

/// Now in seconds since 1970.
pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl History {
    /// The history in the SQLite file at `path`, made if it does not exist: empty at first, with the file's commands
    /// once the disk lane has read them. An unreadable file leaves a history that is only kept in memory.
    pub fn open(path: &Path) -> History {
        let history = History {
            memory: Arc::new(Mutex::new(Memory::new())),
            store: Some(Arc::new(Store::new(path))),
        };
        let memory = history.memory.clone();
        if let Some(store) = &history.store {
            store.queue(move |store| {
                let loaded = Memory::of(store.load());
                let mut memory = lock(&memory);
                let recorded = std::mem::replace(&mut *memory, loaded);
                for run in &recorded.entries {
                    memory.push(run.entry());
                }
            });
        }
        history
    }

    /// An empty history in memory only, for tests.
    pub fn in_memory() -> History {
        History {
            memory: Arc::new(Mutex::new(Memory::new())),
            store: None,
        }
    }

    /// Keeps `entry` with its secrets masked, in memory at once and in the file soon after. It stays rather than
    /// going, since the rest of the line still ranks, suggests and tells what comes next.
    pub fn record(&mut self, entry: Entry) {
        if entry.line.trim().is_empty() {
            return;
        }
        let entry = entry.masked();
        if let Some(store) = &self.store {
            store.write_soon(entry.clone());
        }
        lock(&self.memory).push(entry);
    }

    /// The best command starting with `prefix` in `context`, to show after what was typed, up to its first masked
    /// secret.
    pub fn suggest(&self, prefix: &str, context: &Context) -> Option<String> {
        if prefix.trim().is_empty() {
            return None;
        }
        let context = as_kept(context);
        let line = lock(&self.memory).recent.best_starting(prefix, &context)?;
        typable(line, prefix)
    }

    /// The command most likely to come next in `context` without any input (F210): what followed the previous
    /// command most often, in the same folder before anywhere, up to its first masked secret.
    pub fn next_command(&self, context: &Context) -> Option<String> {
        let context = as_kept(context);
        let previous = context.previous.as_deref()?;
        let memory = lock(&self.memory);
        let line = memory.followers.get(previous)?.index.best_except(previous, &context)?;
        typable(line, "")
    }

    /// The commands containing `needle`, newest first, at most `limit`, as ⌃R lists them.
    pub fn search(&self, needle: &str, limit: usize) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        lock(&self.memory)
            .entries
            .iter()
            .rev()
            .filter(|run| run.line.contains(needle))
            .filter(|run| seen.insert(Arc::clone(&run.line)))
            .take(limit)
            .map(|run| run.line.to_string())
            .collect()
    }

    /// How many commands are in memory.
    pub fn len(&self) -> usize {
        lock(&self.memory).entries.len()
    }

    /// Whether no command is in memory.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Waits at most `limit` until the file's commands are read and every command recorded is written, as quitting
    /// does; whether they are.
    pub fn settle(&self, limit: Duration) -> bool {
        let Some(store) = &self.store else { return true };
        let until = Instant::now() + limit;
        while store.busy.load(Ordering::SeqCst) > 0 {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    }
}

/// `context` with the command before it masked, as the history keeps that command.
fn as_kept(context: &Context) -> Cow<'_, Context> {
    match context.previous.as_deref().and_then(masked) {
        Some(previous) => Cow::Owned(Context {
            previous: Some(previous),
            ..context.clone()
        }),
        None => Cow::Borrowed(context),
    }
}

/// `line` up to its first masked secret, which the user types anew, if that still adds to `typed`.
fn typable(mut line: String, typed: &str) -> Option<String> {
    if let Some(at) = line.find(MASK) {
        line.truncate(at);
    }
    (line.len() > typed.len()).then_some(line)
}

/// The commands in memory, oldest first, with what ranks them.
#[derive(Debug)]
struct Memory {
    entries: VecDeque<Run>,
    /// The number of the first entry; each one gets the next.
    first: u64,
    /// When a run weighs 1 in the indices.
    reference: u64,
    /// The newest `WEIGHED` entries.
    recent: Index,
    /// Per command, the newest `WEIGHED` of those that ended well after it.
    followers: HashMap<Arc<str>, Followers>,
    /// The lines and branches of the runs, and the commands they followed.
    texts: Pool<str>,
    folders: Pool<Path>,
}

#[derive(Debug)]
struct Followers {
    index: Index,
    /// The numbers of the entries in `index`, oldest first.
    numbers: VecDeque<u64>,
}

impl Memory {
    fn new() -> Memory {
        let reference = now();
        Memory {
            entries: VecDeque::new(),
            first: 0,
            reference,
            recent: Index::new(reference),
            followers: HashMap::new(),
            texts: Pool::new(),
            folders: Pool::new(),
        }
    }

    /// The memory of `entries`, oldest first.
    fn of(entries: Vec<Entry>) -> Memory {
        let mut memory = Memory::new();
        for entry in entries {
            memory.push(entry);
        }
        memory
    }

    /// The memory built again from its runs, for indices that a panic left halfway through a push.
    fn rebuilt(&self) -> Memory {
        Memory::of(self.entries.iter().map(Run::entry).collect())
    }

    fn shared(&mut self, entry: Entry) -> Run {
        Run {
            line: self.texts.share(&entry.line),
            folder: self.folders.share(&entry.folder),
            branch: entry.branch.as_deref().map(|branch| self.texts.share(branch)),
            previous: entry.previous.as_deref().map(|previous| self.texts.share(previous)),
            exit_code: entry.exit_code,
            // A run dated ahead, as after the clock was set back, counts as now, so that its weight stays finite.
            started: entry.started.min(now()),
        }
    }

    fn push(&mut self, entry: Entry) {
        let entry = self.shared(entry);
        let number = self.first + self.entries.len() as u64;
        self.recent.add(&entry);
        if let Some(previous) = entry.follows() {
            let reference = self.reference;
            let followers = self.followers.entry(Arc::clone(previous)).or_insert_with(|| Followers {
                index: Index::new(reference),
                numbers: VecDeque::new(),
            });
            followers.index.add(&entry);
            followers.numbers.push_back(number);
            if followers.numbers.len() > WEIGHED
                && let Some(oldest) = followers.numbers.pop_front()
                && let Some(old) = oldest
                    .checked_sub(self.first)
                    .and_then(|at| usize::try_from(at).ok())
                    .and_then(|at| self.entries.get(at))
            {
                followers.index.remove(old);
            }
        }
        self.entries.push_back(entry);
        if self.entries.len() > WEIGHED
            && let Some(leaving) = self.entries.get(self.entries.len() - WEIGHED - 1)
        {
            self.recent.remove(leaving);
        }
        if self.entries.len() > IN_MEMORY {
            self.forget_oldest();
        }
    }

    fn forget_oldest(&mut self) {
        let number = self.first;
        let Some(oldest) = self.entries.pop_front() else {
            return;
        };
        self.first += 1;
        if let Some(previous) = oldest.follows()
            && let Some(followers) = self.followers.get_mut(&**previous)
            && followers.numbers.front() == Some(&number)
        {
            followers.numbers.pop_front();
            followers.index.remove(&oldest);
            if followers.index.is_empty() {
                self.followers.remove(&**previous);
            }
        }
        self.release(oldest);
    }

    /// Lets go of the strings of a run no longer kept.
    fn release(&mut self, run: Run) {
        let Run {
            line,
            folder,
            branch,
            previous,
            ..
        } = run;
        self.folders.release(folder);
        for text in [Some(line), branch, previous].into_iter().flatten() {
            self.texts.release(text);
        }
    }
}

/// The SQLite file and the commands waiting to go into it.
#[derive(Debug)]
struct Store {
    path: PathBuf,
    link: Mutex<Link>,
    waiting: Mutex<Vec<Entry>>,
    /// A job that writes `waiting` is queued.
    writing: AtomicBool,
    /// Jobs queued on the disk lane and not done yet.
    busy: AtomicUsize,
}

#[derive(Debug)]
enum Link {
    Closed,
    Open(Connection),
    /// The file could not be opened; the history stays in memory.
    Broken,
}

impl Store {
    fn new(path: &Path) -> Store {
        Store {
            path: path.to_path_buf(),
            link: Mutex::new(Link::Closed),
            waiting: Mutex::new(Vec::new()),
            writing: AtomicBool::new(false),
            busy: AtomicUsize::new(0),
        }
    }

    /// Runs `job` on the disk lane; whether the lane took it.
    fn queue(self: &Arc<Self>, job: impl FnOnce(&Store) + Send + 'static) -> bool {
        self.busy.fetch_add(1, Ordering::SeqCst);
        let store = self.clone();
        let queued = DISK.try_run(move || {
            let done = DoneOnDrop(store.clone());
            job(&store);
            drop(done);
        });
        if let Err(refused) = queued {
            self.busy.fetch_sub(1, Ordering::SeqCst);
            ide_core::diag::report(
                "keeping the command history",
                format!("the disk lane refused: {refused:?}"),
            );
        }
        queued.is_ok()
    }

    fn write_soon(self: &Arc<Self>, entry: Entry) {
        self.waiting.lock_ignoring_poison().push(entry);
        if self.writing.swap(true, Ordering::SeqCst) {
            return;
        }
        let queued = self.queue(|store| {
            store.writing.store(false, Ordering::SeqCst);
            let batch = std::mem::take(&mut *store.waiting.lock_ignoring_poison());
            if batch.is_empty() {
                return;
            }
            let mut link = store.link.lock_ignoring_poison();
            if let Some(connection) = store.connection(&mut link)
                && let Err(error) = write(connection, &batch)
            {
                ide_core::diag::report("writing the command history", error);
            }
        });
        if !queued {
            self.writing.store(false, Ordering::SeqCst);
        }
    }

    /// The open file, opened now if it was not; none if it cannot be.
    fn connection<'l>(&self, link: &'l mut Link) -> Option<&'l mut Connection> {
        if matches!(link, Link::Closed) {
            *link = match connect(&self.path) {
                Ok(connection) => Link::Open(connection),
                Err(error) => {
                    ide_core::diag::report(
                        "opening the command history",
                        format!("{}: {error}", self.path.display()),
                    );
                    Link::Broken
                }
            };
        }
        match link {
            Link::Open(connection) => Some(connection),
            Link::Closed | Link::Broken => None,
        }
    }

    /// The file's newest commands, oldest first, after the older ones are dropped from it.
    fn load(&self) -> Vec<Entry> {
        let mut link = self.link.lock_ignoring_poison();
        let Some(connection) = self.connection(&mut link) else {
            return Vec::new();
        };
        if let Err(error) = prune(connection, IN_MEMORY) {
            ide_core::diag::report("pruning the command history", error);
        }
        if let Err(error) = mask_stored(connection) {
            ide_core::diag::report("masking the secrets of the command history", error);
        }
        read(connection, IN_MEMORY).unwrap_or_else(|error| {
            ide_core::diag::report("reading the command history", error);
            Vec::new()
        })
    }
}

/// Counts a job of the disk lane done, even one that panicked.
struct DoneOnDrop(Arc<Store>);

impl Drop for DoneOnDrop {
    fn drop(&mut self) {
        self.0.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

fn connect(path: &Path) -> Result<Connection, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    let connection = Connection::open(path).map_err(|error| error.to_string())?;
    // `secure_delete` overwrites what a change or a prune leaves of a row, which would otherwise stay in free space.
    connection
        .execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS commands (
                id INTEGER PRIMARY KEY,
                line TEXT NOT NULL,
                folder TEXT NOT NULL,
                branch TEXT,
                previous TEXT,
                exit_code INTEGER,
                started INTEGER NOT NULL
             );",
        )
        .map_err(|error| error.to_string())?;
    Ok(connection)
}

fn write(connection: &mut Connection, batch: &[Entry]) -> rusqlite::Result<()> {
    let transaction = connection.transaction()?;
    {
        let mut insert = transaction.prepare_cached(
            "INSERT INTO commands (line, folder, branch, previous, exit_code, started) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for entry in batch {
            insert.execute(params![
                entry.line,
                entry.folder.to_string_lossy(),
                entry.branch,
                entry.previous,
                entry.exit_code,
                i64::try_from(entry.started).unwrap_or(i64::MAX)
            ])?;
        }
    }
    transaction.commit()
}

/// The file's `user_version` once every command in it has its secrets masked.
const MASKED: i64 = 1;

/// Masks the secrets of the commands an older version stored as they ran, once per file; how many changed.
fn mask_stored(connection: &mut Connection) -> rusqlite::Result<usize> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version >= MASKED {
        return Ok(0);
    }
    let changed: Vec<(i64, String, Option<String>)> = {
        let mut select = connection.prepare("SELECT id, line, previous FROM commands")?;
        let rows = select.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        rows.flatten()
            .filter_map(|(id, line, previous)| {
                let (new_line, new_previous) = (masked(&line), previous.as_deref().and_then(masked));
                (new_line.is_some() || new_previous.is_some())
                    .then(|| (id, new_line.unwrap_or(line), new_previous.or(previous)))
            })
            .collect()
    };
    let transaction = connection.transaction()?;
    {
        let mut update = transaction.prepare("UPDATE commands SET line = ?2, previous = ?3 WHERE id = ?1")?;
        for (id, line, previous) in &changed {
            update.execute(params![id, line, previous])?;
        }
    }
    transaction.pragma_update(None, "user_version", MASKED)?;
    transaction.commit()?;
    if !changed.is_empty() {
        // The rows as they were stay in the write-ahead log until it is copied into the file and emptied.
        connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    }
    Ok(changed.len())
}

/// Drops all but the newest `keep` commands from the file.
fn prune(connection: &Connection, keep: usize) -> rusqlite::Result<usize> {
    connection.execute(
        "DELETE FROM commands WHERE id < (SELECT MIN(id) FROM (SELECT id FROM commands ORDER BY id DESC LIMIT ?1))",
        params![i64::try_from(keep).unwrap_or(i64::MAX)],
    )
}

/// The newest `most` commands of the file, oldest first.
fn read(connection: &Connection, most: usize) -> rusqlite::Result<Vec<Entry>> {
    let mut statement = connection
        .prepare("SELECT line, folder, branch, previous, exit_code, started FROM commands ORDER BY id DESC LIMIT ?1")?;
    let rows = statement.query_map(params![i64::try_from(most).unwrap_or(i64::MAX)], |row| {
        Ok(Entry {
            line: row.get(0)?,
            folder: PathBuf::from(row.get::<_, String>(1)?),
            branch: row.get(2)?,
            previous: row.get(3)?,
            exit_code: row.get(4)?,
            started: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
        })
    })?;
    let mut entries: Vec<Entry> = rows.flatten().collect();
    entries.reverse();
    Ok(entries)
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
