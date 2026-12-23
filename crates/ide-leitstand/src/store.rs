//! What the Leitstand keeps on this Mac (E167, E168, E190): each order's log as JSON lines and its specification, the
//! confirmations and the dates of the recurring orders of each project (B47), and across projects the daily account
//! and the quota book, all in the app's data
//! folder and never in a repository. Everything here blocks and belongs on the disk lane.

use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use ide_factory::budget::DailyAccount;
use ide_factory::log::{LogEntry, LogFailure};
use ide_factory::quota::QuotaBook;
use ide_factory::workflow::recurring::Schedule;
use ide_factory::workflow::rules::Confirmations;
use ide_factory::{OrderId, RestoreProblem, UnreadFile};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::learning::Dates;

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

/// The specification of `order` (E178).
pub(super) fn spec_file(project: &Path, order: &OrderId) -> PathBuf {
    orders(project).join(format!("{}.spec.md", order.0))
}

/// Where the agent configuration of `order` is frozen, outside anything its builder may write (E172).
pub(super) fn frozen(project: &Path, order: &OrderId) -> PathBuf {
    project.join("frozen").join(&order.0)
}

/// The copies of the files `order` brings along from outside the project (E219), which its agents read but do not
/// write.
pub(super) fn attachments(project: &Path, order: &OrderId) -> PathBuf {
    project.join("attachments").join(&order.0)
}

/// The folder of the drafts of orders, one folder each (E219).
pub(super) fn drafts(project: &Path) -> PathBuf {
    project.join("drafts")
}

/// A folder of its own for one run of a gate or setup command of `order`: its temporary files and pictures.
pub(super) fn run_folder(project: &Path, order: &OrderId, run: u64) -> PathBuf {
    project.join("runs").join(&order.0).join(run.to_string())
}

/// The folder where the builder of `order` asks for checks (E493), which goes with the order's runs.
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
    gone(std::fs::remove_file(log_file(project, order)))?;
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
/// in shape first, so the next entry starts a line of its own and is read after a restart (E167). With them, the logs
/// that could not be read or put back in shape, whose orders would otherwise be missing without a word.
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
        let read = std::fs::read_to_string(path).and_then(|text| repair(path, &text).map(|()| text));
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

/// Cuts a log back to the lines a restart reads, through a file beside it; what no longer counts is kept in a file
/// of its own for a look by hand, and nothing is cut before it is there. A log a newer build wrote in stays whole
/// (E519).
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

/// What appending a step's groups came to.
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
        let _ = log.set_len(length).and_then(|()| log.sync_data());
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
fn load<T: DeserializeOwned + Default>(file: &Path) -> io::Result<T> {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

/// Moves `file` out of the way under a name of the time `wall` nothing has yet, and gives that name.
fn set_aside(file: &Path, wall: u64) -> io::Result<String> {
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

/// A kept file that could not be read.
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

fn write<T: Serialize>(file: &Path, value: &T) -> io::Result<()> {
    write_atomically(file, &serde_json::to_vec_pretty(value)?)
}

/// Writes `value` to `file`, but never over something that cannot be read, which is set aside first.
fn save<T: Serialize + DeserializeOwned + Default>(file: &Path, value: &T) {
    let clear = || match load::<T>(file) {
        Ok(_) => Ok(()),
        Err(_) => set_aside(file, super::clock::wall_now()).map(drop),
    };
    if let Err(error) = clear().and_then(|()| write(file, value)) {
        ide_core::diag::report("writing what the Leitstand keeps", error);
    }
}

/// The confirmations of the project (E190); ones that cannot be read confirm nothing.
pub(super) fn load_confirmations(project: &Path, wall: u64) -> (Confirmations, Option<RestoreProblem>) {
    match load_or_set_aside(&confirmations_file(project), wall) {
        Ok(confirmations) => (confirmations, None),
        Err(unread) => (Confirmations::default(), Some(unread.problem())),
    }
}

pub(super) fn save_confirmations(project: &Path, confirmations: &Confirmations) {
    save(&confirmations_file(project), confirmations);
}

/// When each recurring order of the project last came (B47). Dates set aside at `wall` start anew from then, which is
/// kept at once, as an order without a date would be due; where that fails the damaged ones go back, so the next start
/// finds them.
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
        let _ = std::fs::rename(file.with_file_name(aside), &file);
    }
    (Dates::Known(schedule), Some(unread.problem()))
}

/// Keeps when each recurring order of the project last came.
pub(super) fn save_schedule(project: &Path, schedule: &Schedule) {
    save(&schedule_file(project), schedule);
}

/// The daily account across projects (E168).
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

/// The quota book across projects (C65); the agents' next answers fill an empty one again.
pub(super) fn load_quotas(base: &Path, wall: u64) -> QuotaBook {
    load_or_set_aside(&quotas_file(base), wall).unwrap_or_default()
}

pub(super) fn save_quotas(base: &Path, quotas: &QuotaBook) {
    save(&quotas_file(base), quotas);
}

#[cfg(test)]
mod tests {
    use ide_factory::budget::Spend;
    use ide_factory::event::{Event, Phase};
    use ide_factory::log::{LOG_VERSION, LogFailure, read};
    use ide_factory::quota::{QuotaKey, QuotaObservation, QuotaStatus};
    use ide_factory::{Stamp, workflow::rules::Confirmations};

    use super::*;

    fn temp(name: &str) -> ide_core::testing::Scratch {
        ide_core::testing::scratch(&format!("leitstand-store-{name}"))
    }

    fn entry(order: &str, seq: u64) -> LogEntry {
        LogEntry {
            v: LOG_VERSION,
            order: OrderId(order.into()),
            seq,
            at: Stamp::new(seq, 1_700_000_000_000 + seq),
            event: Event::Phase { phase: Phase::Refs },
        }
    }

    fn line(order: &str, seq: u64) -> String {
        entry(order, seq).line().unwrap()
    }

    #[test]
    fn each_order_log_gets_its_own_lines_in_order_and_reads_back() {
        let project = temp("logs");
        let entries = [entry("a", 0), entry("b", 0), entry("a", 1)];
        let groups = group(&project, &entries);
        assert_eq!(groups.len(), 2);
        let appended = append_all(&groups);
        assert_eq!(appended.written, [(OrderId("a".into()), 2), (OrderId("b".into()), 1)]);
        assert!(append_all(&group(&project, &[entry("a", 2)])).failed.is_empty());
        let (logs, unread) = read_logs(&project);
        assert!(unread.is_empty());
        assert_eq!(logs.len(), 2);
        let a = read(&logs[0]);
        assert_eq!(a.entries.iter().map(|e| e.seq).collect::<Vec<_>>(), [0, 1, 2]);
        assert!(!a.cut && a.stopped_at.is_none());
    }

    #[test]
    fn a_log_that_cannot_be_read_is_named_and_the_others_come_back() {
        let project = temp("unreadable");
        append_all(&group(&project, &[entry("a", 0), entry("b", 0)]));
        std::fs::write(log_file(&project, &OrderId("b".into())), [0xff, 0xfe]).unwrap();
        let (logs, unread) = read_logs(&project);
        assert_eq!(logs.len(), 1);
        let named: Vec<_> = unread.iter().map(|p| (p.order.clone(), p.unreadable)).collect();
        assert_eq!(named, [(Some(OrderId("b".into())), true)]);
    }

    #[test]
    fn a_log_that_cannot_be_written_is_named() {
        let project = temp("unwritable");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(orders(&project), "a file where the folder should be").unwrap();
        let appended = append_all(&group(&project, &[entry("a", 0), entry("a", 1)]));
        let failure = LogFailure {
            order: OrderId("a".into()),
            seq: 0,
        };
        assert_eq!(appended.failed, [failure]);
        assert!(appended.holds_back(&OrderId("a".into())));
    }

    #[test]
    fn entries_that_do_not_continue_the_log_are_not_written() {
        let project = temp("gap");
        assert_eq!(append_all(&group(&project, &[entry("a", 0)])).written.len(), 1);
        let gap = append_all(&group(&project, &[entry("a", 2)]));
        assert_eq!(gap.refused, [OrderId("a".into())]);
        assert!(
            gap.failed.is_empty(),
            "the failure the gap follows was reported already"
        );
        let again = append_all(&group(&project, &[entry("a", 0)]));
        assert_eq!(again.refused.len(), 1, "an entry is never written twice");
        assert_eq!(append_all(&group(&project, &[entry("a", 1)])).written.len(), 1);
        let a = read(&std::fs::read_to_string(log_file(&project, &OrderId("a".into()))).unwrap());
        assert_eq!(a.entries.iter().map(|e| e.seq).collect::<Vec<_>>(), [0, 1]);
    }

    /// Restores the logs as the app does at its start, appends `seq` to order `a`, and reads its log back.
    fn restart_and_append(project: &Path, seq: u64) -> ide_factory::log::Read {
        let (logs, _) = read_logs(project);
        assert_eq!(logs.len(), 1);
        let appended = append_all(&group(project, &[entry("a", seq)]));
        assert_eq!(appended.written, [(OrderId("a".into()), seq + 1)]);
        read(&std::fs::read_to_string(log_file(project, &OrderId("a".into()))).unwrap())
    }

    #[test]
    fn a_crash_in_the_middle_of_a_line_is_cut_back_before_the_next_entry() {
        let project = temp("cut");
        let file = log_file(&project, &OrderId("a".into()));
        let whole = format!("{}{}", line("a", 0), line("a", 1));
        std::fs::create_dir_all(orders(&project)).unwrap();
        std::fs::write(&file, &whole[..whole.len() - 9]).unwrap();
        let back = restart_and_append(&project, 1);
        assert_eq!((back.entries.len(), back.cut, back.stopped_at), (2, false, None));
        let kept = std::fs::read_to_string(file.with_extension("1.dropped")).unwrap();
        assert!(line("a", 1).starts_with(&kept), "the cut line is kept aside");
    }

    #[test]
    fn a_crash_before_the_line_break_keeps_the_entry_and_the_next_one_starts_a_line() {
        let project = temp("unbroken");
        let file = log_file(&project, &OrderId("a".into()));
        let whole = format!("{}{}", line("a", 0), line("a", 1));
        std::fs::create_dir_all(orders(&project)).unwrap();
        std::fs::write(&file, &whole[..whole.len() - 1]).unwrap();
        let back = restart_and_append(&project, 2);
        assert_eq!((back.entries.len(), back.cut, back.stopped_at), (3, false, None));
        std::fs::write(&file, &whole[..whole.len() - 1]).unwrap();
        let appended = append_all(&group(&project, &[entry("a", 2)]));
        assert_eq!(appended.written.len(), 1, "also without the repair at the start");
        let back = read(&std::fs::read_to_string(&file).unwrap());
        assert_eq!((back.entries.len(), back.stopped_at), (3, None));
    }

    #[test]
    fn a_damaged_line_is_set_aside_so_later_entries_are_read_again() {
        let project = temp("damaged");
        let file = log_file(&project, &OrderId("a".into()));
        std::fs::create_dir_all(orders(&project)).unwrap();
        std::fs::write(&file, format!("{}garbage\n{}", line("a", 0), line("a", 1))).unwrap();
        let back = restart_and_append(&project, 1);
        assert_eq!((back.entries.len(), back.stopped_at), (2, None));
    }

    /// The log of order `a` with one entry and `rest` after it, as an earlier run left it.
    fn log_with(project: &Path, rest: &str) -> PathBuf {
        let file = log_file(project, &OrderId("a".into()));
        std::fs::create_dir_all(orders(project)).unwrap();
        std::fs::write(&file, format!("{}{rest}", line("a", 0))).unwrap();
        file
    }

    #[test]
    fn a_second_damage_keeps_what_the_first_one_dropped() {
        let project = temp("dropped-twice");
        let file = log_with(&project, "first\n");
        read_logs(&project);
        log_with(&project, "second\n");
        read_logs(&project);
        log_with(&project, "second\n");
        read_logs(&project);
        let kept = |n: u32| std::fs::read_to_string(file.with_extension(format!("{n}.dropped"))).ok();
        assert_eq!(kept(1).as_deref(), Some("first\n"));
        assert_eq!(kept(2).as_deref(), Some("second\n"));
        assert_eq!(kept(3), None, "the same damage is kept once");
    }

    #[cfg(unix)]
    #[test]
    fn a_log_whose_damaged_end_cannot_be_kept_is_not_cut_and_its_order_is_named() {
        use std::os::unix::fs::PermissionsExt;
        let project = temp("undroppable");
        let file = log_with(&project, "garbage\n");
        let before = std::fs::read(&file).unwrap();
        let writable = |yes: bool| {
            let mode = if yes { 0o755 } else { 0o555 };
            std::fs::set_permissions(orders(&project), std::fs::Permissions::from_mode(mode)).unwrap();
        };
        writable(false);
        let (logs, problems) = read_logs(&project);
        writable(true);
        assert!(
            logs.is_empty(),
            "its order does not run on a log that cannot be written on"
        );
        assert!(problems[0].unreadable && problems[0].order == Some(OrderId("a".into())));
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn a_log_a_newer_build_wrote_in_stays_whole() {
        let project = temp("newer");
        let newer = line("a", 1).replace("\"v\":1", "\"v\":2");
        let file = log_with(&project, &newer);
        let before = std::fs::read_to_string(&file).unwrap();
        let (logs, problems) = read_logs(&project);
        assert_eq!((logs, problems.len()), (vec![before.clone()], 0));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        assert_eq!(
            std::fs::read_dir(orders(&project)).unwrap().count(),
            1,
            "nothing is set aside"
        );
    }

    #[test]
    fn damaged_dates_are_set_aside_and_make_no_recurring_order_due() {
        use ide_factory::workflow::recurring::{Interval, RecurringOrder};
        let project = temp("dates");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(schedule_file(&project), "{\"slots\":").unwrap();
        let (dates, problem) = load_dates(&project, 7);
        let file = problem.and_then(|p| p.file).unwrap();
        assert!(file.dates());
        let aside = project.join(file.aside.unwrap());
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{\"slots\":");
        let list = [RecurringOrder::new(
            "Dead code",
            "Remove it.",
            &["it builds"],
            Interval::Daily,
        )];
        let again = load_dates(&project, 8);
        assert!(again.1.is_none(), "told once");
        for dates in [dates, again.0] {
            let Dates::Known(mut schedule) = dates else {
                panic!("they start anew");
            };
            assert!(schedule.due(&list, 8, |_| false).is_empty());
        }
    }

    #[test]
    fn dates_the_disk_does_not_give_are_unknown_and_stay_where_they_are() {
        let project = temp("dates-unread");
        std::fs::create_dir_all(schedule_file(&project)).unwrap();
        let (dates, problem) = load_dates(&project, 7);
        assert!(matches!(dates, Dates::Unknown));
        assert_eq!(problem.and_then(|p| p.file).unwrap().aside, None);
        assert!(schedule_file(&project).is_dir());
    }

    #[test]
    fn damaged_confirmations_confirm_nothing_and_are_never_written_over() {
        let project = temp("confirmations");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(confirmations_file(&project), "damaged").unwrap();
        save_confirmations(&project, &Confirmations::new(["abc".to_string()]));
        assert!(load_confirmations(&project, 7).0.has("abc"));
        std::fs::write(confirmations_file(&project), "damaged again").unwrap();
        let (none, problem) = load_confirmations(&project, 7);
        assert_eq!(none, Confirmations::default());
        assert!(problem.is_some_and(|p| p.file.is_some_and(|f| !f.dates() && f.aside.is_some())));
        let mut aside: Vec<String> = std::fs::read_dir(&project)
            .unwrap()
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect();
        aside.sort();
        assert_eq!(aside, ["damaged", "damaged again"]);
    }

    #[test]
    fn a_last_line_longer_than_what_is_read_at_once_is_found() {
        let project = temp("long");
        let mut long = entry("a", 1);
        long.event = Event::Findings {
            text: "x".repeat(10_000),
            round: false,
        };
        let appended = append_all(&group(&project, &[entry("a", 0), long]));
        assert_eq!(appended.written, [(OrderId("a".into()), 2)]);
        assert_eq!(append_all(&group(&project, &[entry("a", 2)])).written.len(), 1);
    }

    #[test]
    fn the_day_the_quotas_and_the_confirmations_come_back_as_kept() {
        let base = temp("kept");
        let mut day = DailyAccount::new("2026-11-16");
        day.add("2026-11-16", Some("anthropic-api"), &Spend::new(1.5, 100, 0.0));
        assert_eq!(
            load_day(&base).unwrap(),
            DailyAccount::default(),
            "nothing was spent yet"
        );
        save_day(&base, &day).unwrap();
        assert_eq!(load_day(&base).unwrap(), day);
        let mut quotas = QuotaBook::default();
        for (window, utilization) in [("five_hour", 0.4), ("seven_day", 0.8)] {
            quotas.observe(QuotaObservation {
                key: QuotaKey {
                    account: "me".into(),
                    service: "claude-subscription".into(),
                    window: window.into(),
                },
                utilization: Some(utilization),
                status: QuotaStatus::Allowed,
                window_seconds: 18_000,
                resets_at: Some(1_700_000_000_000),
                observed_at: 1_699_999_000_000,
            });
        }
        save_quotas(&base, &quotas);
        assert_eq!(load_quotas(&base, 7), quotas);
        let project = project(&base, Path::new("/work/shop"));
        assert_eq!(load_confirmations(&project, 7), (Confirmations::default(), None));
        let confirmed = Confirmations::new(["abc".to_string()]);
        save_confirmations(&project, &confirmed);
        assert!(load_confirmations(&project, 7).0.has("abc"));
    }

    #[test]
    fn two_writers_of_one_file_each_leave_it_whole_and_nothing_beside_it() {
        let base = temp("whole");
        let file = base.join("intake.json");
        let writers: Vec<_> = b"ab"
            .iter()
            .copied()
            .map(|byte| {
                let file = file.clone();
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        write_atomically(&file, &[byte; 4096]).unwrap();
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let bytes = std::fs::read(&file).unwrap();
        assert!(bytes.len() == 4096 && bytes.iter().all(|b| *b == bytes[0]));
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 1);
    }
}
