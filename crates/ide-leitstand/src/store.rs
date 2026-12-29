//! What the Leitstand keeps on this Mac (E167, E168, E190): each order's log as JSON lines and its specification, the
//! confirmations and the dates of the recurring orders of each project (B47), and across projects the daily account
//! and the quota book, all in the app's data
//! folder and never in a repository. Everything here blocks and belongs on the disk lane.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use ide_factory::budget::DailyAccount;
use ide_factory::log::{LogEntry, LogFailure};
use ide_factory::quota::QuotaBook;
use ide_factory::workflow::recurring::Schedule;
use ide_factory::workflow::rules::Confirmations;
use ide_factory::{OrderId, RestoreProblem, UnreadFile};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::learned::Dates;

/// The issues taken in as orders, by their page, kept per project on this Mac.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Taken {
    taken: BTreeSet<String>,
}

pub(super) fn taken_file(project: &Path) -> PathBuf {
    project.join("intake.json")
}

/// The issues taken in before. A record that cannot be read is no empty one: every issue would become an order again.
pub(super) fn load_taken(project: &Path) -> io::Result<BTreeSet<String>> {
    match std::fs::read(taken_file(project)) {
        Ok(bytes) => Ok(serde_json::from_slice::<Taken>(&bytes)?.taken),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error),
    }
}

pub(super) fn save_taken(project: &Path, taken: BTreeSet<String>) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(&Taken { taken }).map_err(io::Error::other)?;
    write_atomically(&taken_file(project), &bytes)
}

/// Merge on the serial disk lane. Never write the stale snapshot from before the network read.
pub(super) fn remember_taken(project: &Path, url: String) -> io::Result<()> {
    let mut taken = load_taken(project)?;
    if taken.insert(url) {
        save_taken(project, taken)?;
    }
    Ok(())
}

/// The folder of everything the Leitstand keeps.
pub(super) fn base() -> PathBuf {
    ide_core::paths::data_dir().join("leitstand")
}

/// The folder of what the Leitstand keeps for the project at `root`, beside the folder of its worktrees.
pub(super) fn project(base: &Path, root: &Path) -> PathBuf {
    base.join(ide_core::paths::project_key(root))
}

/// The folder of the orders' logs and specifications.
pub(super) fn orders(project: &Path) -> PathBuf {
    project.join("orders")
}

pub(super) fn log_file(project: &Path, order: &OrderId) -> PathBuf {
    orders(project).join(format!("{}.jsonl", order.0))
}

pub(super) fn spec_file(project: &Path, order: &OrderId) -> PathBuf {
    orders(project).join(format!("{}.spec.md", order.0))
}

/// Where the agent configuration of `order` is frozen, outside anything its builder may write.
pub(super) fn frozen(project: &Path, order: &OrderId) -> PathBuf {
    project.join("frozen").join(&order.0)
}

/// The copies of the files `order` brings along from outside the project, which its agents read but do not write.
pub(super) fn attachments(project: &Path, order: &OrderId) -> PathBuf {
    project.join("attachments").join(&order.0)
}

/// The folder of the drafts of orders, one folder each.
pub(super) fn drafts(project: &Path) -> PathBuf {
    project.join("drafts")
}

/// A folder of its own for one run of a gate or setup command of `order`: its temporary files and pictures.
pub(super) fn run_folder(project: &Path, order: &OrderId, run: u64) -> PathBuf {
    project.join("runs").join(&order.0).join(run.to_string())
}

/// The folder where the builder of `order` asks for checks, which goes with the order's runs.
pub(super) fn desk(project: &Path, order: &OrderId) -> PathBuf {
    project.join("runs").join(&order.0).join("desk")
}

/// Removes the log, the specification, the frozen configuration and the runs of `order`; what is missing already is
/// no error.
pub(super) fn delete_order(project: &Path, order: &OrderId) -> io::Result<()> {
    let gone = |result: io::Result<()>| match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    };
    // If the server stopped between appending Created and updating intake.json, the restored
    // order kept the page out of intake. Preserve that protection before removing its log.
    let log = log_file(project, order);
    if log.try_exists()? {
        use std::io::BufRead;
        let mut first = String::new();
        std::io::BufReader::new(std::fs::File::open(&log)?).read_line(&mut first)?;
        if let Some(entry) = ide_factory::log::read(&first).entries.first()
            && let ide_factory::event::Event::Created { options, .. } = &entry.event
            && let Some(issue) = options.issue.as_ref().filter(|issue| issue.release().is_some())
        {
            remember_taken(project, issue.url.clone())?;
        }
    }
    gone(std::fs::remove_file(log))?;
    gone(std::fs::remove_file(spec_file(project, order)))?;
    gone(std::fs::remove_dir_all(frozen(project, order)))?;
    ide_factory::order_files::remove_dir(&attachments(project, order))?;
    gone(std::fs::remove_dir_all(project.join("runs").join(&order.0)))
}

fn confirmations_file(project: &Path) -> PathBuf {
    project.join(UnreadFile::CONFIRMATIONS)
}

fn schedule_file(project: &Path) -> PathBuf {
    project.join(UnreadFile::DATES)
}

fn day_file(base: &Path) -> PathBuf {
    base.join("day.json")
}

fn quotas_file(base: &Path) -> PathBuf {
    base.join("quotas.json")
}

/// The texts of every order log of the project, in the order of their names, as they were read; each log is put back
/// in shape first, so the next entry starts a line of its own and is read after a restart. With them, the logs that
/// could not be read or put back in shape, whose orders would otherwise be missing without a word.
pub(super) fn read_logs(project: &Path) -> (Vec<String>, Vec<RestoreProblem>) {
    let unreadable = |log: usize, order: Option<OrderId>, error: io::Error| {
        ide_core::diag::report("reading an order log", error);
        RestoreProblem {
            log,
            order,
            cut: false,
            stopped_at: None,
            unreadable: true,
            newer: false,
            file: None,
        }
    };
    let listed = std::fs::read_dir(orders(project)).and_then(|entries| {
        entries
            .map(|entry| entry.map(|e| e.path()))
            .collect::<io::Result<Vec<PathBuf>>>()
    });
    let mut files = match listed {
        Ok(files) => files,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Default::default(),
        Err(error) => return (Vec::new(), vec![unreadable(0, None, error)]),
    };
    files.retain(|path| path.extension().is_some_and(|x| x == "jsonl"));
    files.sort();
    let (mut logs, mut problems) = (Vec::new(), Vec::new());
    for (index, path) in files.iter().enumerate() {
        let read = read_log(path).and_then(|text| repair(path, &text).map(|()| text));
        match read {
            Ok(text) => logs.push(text),
            Err(error) => {
                let order = path.file_stem().map(|id| OrderId(id.to_string_lossy().into_owned()));
                problems.push(unreadable(index, order, error));
            }
        }
    }
    (logs, problems)
}

/// The text of the log at `path`; an append cut inside a character ends in a replacement character, so its line is cut
/// like any other half-written one.
fn read_log(path: &Path) -> io::Result<String> {
    let bytes = std::fs::read(path)?;
    String::from_utf8(bytes).or_else(|error| {
        let (whole, torn) = error.as_bytes().split_at(error.utf8_error().valid_up_to());
        if !whole.contains(&b'\n') || torn.contains(&b'\n') {
            return Err(io::Error::new(io::ErrorKind::InvalidData, error));
        }
        let mut text = String::from_utf8_lossy(whole).into_owned();
        text.push(char::REPLACEMENT_CHARACTER);
        Ok(text)
    })
}

/// Cuts a log back to the lines a restart reads, through a file beside it; what no longer counts is kept in a file
/// of its own for a look by hand, and nothing is cut before it is there. A log a newer build wrote in stays whole.
fn repair(file: &Path, text: &str) -> io::Result<()> {
    let Some(repair) = ide_factory::log::repair(text) else {
        return Ok(());
    };
    if !repair.dropped.trim().is_empty() {
        keep_dropped(file, repair.dropped.as_bytes())?;
    }
    write_atomically(file, repair.kept.as_bytes())
}

/// Keeps `dropped` beside `log` under a name nothing has yet, unless an earlier try kept the same there.
fn keep_dropped(log: &Path, dropped: &[u8]) -> io::Result<()> {
    for number in 1..=u32::MAX {
        let aside = log.with_extension(format!("{number}.dropped"));
        let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&aside) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                // One that cannot be read counts as another, so nothing is taken for kept that may not be.
                if std::fs::read(&aside).is_ok_and(|kept| kept == dropped) {
                    return Ok(());
                }
                continue;
            }
            Err(error) => return Err(error),
        };
        return file.write_all(dropped).and_then(|()| file.sync_all());
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

/// One order's entries of a step, for its log.
pub(super) struct Group {
    order: OrderId,
    file: PathBuf,
    /// The place of the first entry.
    first: u64,
    /// The place after the last entry.
    next: u64,
    /// The lines; `None` when an entry cannot be written as JSON.
    text: Option<String>,
}

impl Group {
    pub(super) fn failure(&self) -> LogFailure {
        LogFailure {
            order: self.order.clone(),
            seq: self.first,
        }
    }
}

/// `entries` grouped by their order's log, each group's lines in order.
pub(super) fn group(project: &Path, entries: &[LogEntry]) -> Vec<Group> {
    let mut groups: BTreeMap<OrderId, Group> = BTreeMap::new();
    for entry in entries {
        let group = groups.entry(entry.order.clone()).or_insert_with(|| Group {
            order: entry.order.clone(),
            file: log_file(project, &entry.order),
            first: entry.seq,
            next: entry.seq,
            text: Some(String::new()),
        });
        group.next = entry.seq + 1;
        match (entry.line(), &mut group.text) {
            (Ok(line), Some(text)) => text.push_str(&line),
            (Err(error), text) => {
                ide_core::diag::report("writing an order log entry as JSON", error);
                *text = None;
            }
            (Ok(_), None) => {}
        }
    }
    groups.into_values().collect()
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Appended {
    /// The orders whose log is on disk up to the entry before this place.
    pub(super) written: Vec<(OrderId, u64)>,
    /// The orders whose entries could not be written.
    pub(super) failed: Vec<LogFailure>,
    /// The orders whose entries were not written because they do not continue the log: they build on entries that
    /// failed before, whose order hears of it from that failure.
    pub(super) refused: Vec<OrderId>,
}

impl Appended {
    /// Whether the effects of `order` must not run.
    pub(super) fn holds_back(&self, order: &OrderId) -> bool {
        self.failed.iter().any(|f| f.order == *order) || self.refused.contains(order)
    }
}

/// Appends each group to its log, on disk before it returns.
pub(super) fn append_all(groups: &[Group]) -> Appended {
    let mut out = Appended::default();
    for group in groups {
        let Some(text) = &group.text else {
            out.failed.push(group.failure());
            continue;
        };
        match append(&group.file, group.first, text) {
            Ok(true) => out.written.push((group.order.clone(), group.next)),
            Ok(false) => {
                ide_core::diag::report(
                    "writing an order log",
                    format!(
                        "entries of {} from {} on do not continue its log",
                        group.order, group.first
                    ),
                );
                out.refused.push(group.order.clone());
            }
            Err(error) => {
                ide_core::diag::report("writing an order log", error);
                out.failed.push(group.failure());
            }
        }
    }
    out
}

/// Appends `text`, whose first entry is the `first`th, if the log ends with the entry before it; `false` if it does
/// not. A failed write is cut off again, so the log keeps ending with a whole line.
fn append(file: &Path, first: u64, text: &str) -> io::Result<bool> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(file)?;
    let (last, broken) = last_line(&mut log)?;
    let next = match last {
        None => 0,
        Some(line) => match ide_factory::log::read(&line).entries.as_slice() {
            [entry] => entry.seq + 1,
            _ => return Ok(false),
        },
    };
    if next != first {
        return Ok(false);
    }
    let length = log.metadata()?.len();
    let mut bytes = Vec::with_capacity(text.len() + 1);
    if !broken && length > 0 {
        bytes.push(b'\n');
    }
    bytes.extend_from_slice(text.as_bytes());
    let written = log.write_all(&bytes).and_then(|()| log.sync_data());
    if let Err(error) = written {
        if let Err(error) = log.set_len(length).and_then(|()| log.sync_data()) {
            ide_core::diag::report("cutting a failed entry off an order log", error);
        }
        return Err(error);
    }
    Ok(true)
}

/// The log's last line that is not empty, and whether the log ends with a line break.
fn last_line(log: &mut std::fs::File) -> io::Result<(Option<String>, bool)> {
    const CHUNK: u64 = 4096;
    let length = log.metadata()?.len();
    let mut tail: Vec<u8> = Vec::new();
    let mut start = length;
    loop {
        let trimmed = tail.iter().rposition(|b| !b.is_ascii_whitespace());
        let line_start = trimmed.and_then(|end| tail[..end].iter().rposition(|b| *b == b'\n'));
        if line_start.is_some() || start == 0 {
            break;
        }
        let from = start.saturating_sub(CHUNK.max(length - start));
        let mut chunk = vec![0; usize::try_from(start - from).unwrap_or(0)];
        log.seek(SeekFrom::Start(from))?;
        log.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&tail);
        tail = chunk;
        start = from;
    }
    let broken = tail.last().is_none_or(|b| *b == b'\n');
    let Some(end) = tail.iter().rposition(|b| !b.is_ascii_whitespace()) else {
        return Ok((None, broken));
    };
    let begin = tail[..end].iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1);
    Ok((Some(String::from_utf8_lossy(&tail[begin..=end]).into_owned()), broken))
}

/// Writes `text` to `file` whole, through a file beside it, so a crash or a power loss leaves the old or the new one.
pub(super) fn write_atomically(file: &Path, text: &[u8]) -> io::Result<()> {
    ide_core::atomic_write::write(file, text)
}

/// What `file` keeps, the default where there is none yet, or why it cannot be read: `InvalidData` when it is damaged.
pub(super) fn load<T: DeserializeOwned + Default>(file: &Path) -> io::Result<T> {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

/// Moves `file` out of the way under a name of the time `wall` nothing has yet, and gives that name.
pub(super) fn set_aside(file: &Path, wall: u64) -> io::Result<String> {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let free = (0..=u32::MAX)
        .map(|n| match n {
            0 => format!("{stem}-unreadable-{wall}.json"),
            n => format!("{stem}-unreadable-{wall}-{n}.json"),
        })
        .find(|name| std::fs::symlink_metadata(file.with_file_name(name)).is_err())
        .ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
    std::fs::rename(file, file.with_file_name(&free))?;
    Ok(free)
}

struct Unread(UnreadFile);

impl Unread {
    fn problem(self) -> RestoreProblem {
        RestoreProblem {
            log: 0,
            order: None,
            cut: false,
            stopped_at: None,
            unreadable: true,
            newer: false,
            file: Some(self.0),
        }
    }
}

/// The problem where drafts of the folder cannot be read, which all stay where they are.
pub(super) fn unread_drafts() -> RestoreProblem {
    Unread(UnreadFile {
        name: UnreadFile::DRAFTS.to_string(),
        aside: None,
    })
    .problem()
}

/// What `file` keeps; a damaged one is set aside at `wall`, one the disk does not give stays where it is.
fn load_or_set_aside<T: DeserializeOwned + Default>(file: &Path, wall: u64) -> Result<T, Unread> {
    load(file).map_err(|error| {
        let damaged = error.kind() == io::ErrorKind::InvalidData;
        ide_core::diag::report("reading what the Leitstand keeps", error);
        let aside = damaged.then(|| set_aside(file, wall)).and_then(|moved| {
            moved
                .inspect_err(|error| ide_core::diag::report("setting a damaged file aside", error))
                .ok()
        });
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Unread(UnreadFile { name, aside })
    })
}

pub(super) fn write<T: Serialize>(file: &Path, value: &T) -> io::Result<()> {
    write_atomically(file, &serde_json::to_vec_pretty(value)?)
}

/// Writes `value` to `file`, but never over something that cannot be read: a damaged file is set aside first, one the
/// disk does not give stays where it is, and `value` is not kept then.
fn save<T: Serialize + DeserializeOwned + Default>(file: &Path, value: &T) {
    let clear = || match load::<T>(file) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            ide_core::diag::report("reading what the Leitstand keeps", error);
            set_aside(file, super::clock::wall_now()).map(drop)
        }
        Err(error) => Err(error),
    };
    if let Err(error) = clear().and_then(|()| write(file, value)) {
        ide_core::diag::report("writing what the Leitstand keeps", error);
    }
}

/// The confirmations of the project; ones that cannot be read confirm nothing.
pub(super) fn load_confirmations(project: &Path, wall: u64) -> (Confirmations, Option<RestoreProblem>) {
    match load_or_set_aside(&confirmations_file(project), wall) {
        Ok(confirmations) => (confirmations, None),
        Err(unread) => (Confirmations::default(), Some(unread.problem())),
    }
}

pub(super) fn save_confirmations(project: &Path, confirmations: &Confirmations) {
    save(&confirmations_file(project), confirmations);
}

/// When each recurring order of the project last came. Dates set aside at `wall` start anew from then, which is kept at
/// once, as an order without a date would be due; where that fails the damaged ones go back, so the next start finds
/// them.
pub(super) fn load_dates(project: &Path, wall: u64) -> (Dates, Option<RestoreProblem>) {
    let file = schedule_file(project);
    let unread = match load_or_set_aside(&file, wall) {
        Ok(schedule) => return (Dates::Known(schedule), None),
        Err(unread) => unread,
    };
    let Some(aside) = &unread.0.aside else {
        return (Dates::Unknown, Some(unread.problem()));
    };
    let schedule = Schedule::after_loss(wall);
    if let Err(error) = write(&file, &schedule) {
        ide_core::diag::report("starting the dates of recurring orders anew", error);
        if let Err(error) = std::fs::rename(file.with_file_name(aside), &file) {
            ide_core::diag::report("putting damaged dates of recurring orders back", error);
        }
    }
    (Dates::Known(schedule), Some(unread.problem()))
}

/// Keeps when each recurring order of the project last came.
pub(super) fn save_schedule(project: &Path, schedule: &Schedule) {
    save(&schedule_file(project), schedule);
}

/// The daily account across projects.
pub(super) fn load_day(base: &Path) -> io::Result<DailyAccount> {
    load(&day_file(base))
}

/// Moves the daily account out of the way, under a name of the time `wall`.
pub(super) fn set_day_aside(base: &Path, wall: u64) -> io::Result<()> {
    set_aside(&day_file(base), wall).map(drop)
}

pub(super) fn save_day(base: &Path, day: &DailyAccount) -> io::Result<()> {
    write(&day_file(base), day)
}

/// The quota book across projects; the agents' next answers fill an empty one again.
pub(super) fn load_quotas(base: &Path, wall: u64) -> QuotaBook {
    load_or_set_aside(&quotas_file(base), wall).unwrap_or_else(|Unread(_)| QuotaBook::default())
}

pub(super) fn save_quotas(base: &Path, quotas: &QuotaBook) {
    save(&quotas_file(base), quotas);
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
