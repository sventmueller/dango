//! Telling at launch that an earlier run ended without quitting, and what it left about why (E355): each running app
//! keeps a mark named after its process number and start time in a folder of the data folder, which a normal quit
//! removes. A mark whose process is gone is taken by exactly one launch, also when several start at once, which may
//! then offer a report of the run's last panic in `app.log` and the crash report macOS wrote, masked and never whole.

mod ips;

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use ide_core::diag::unless_missing;
use ide_core::small_file::{self, Links};

/// The marks' folder in the data folder.
pub const FOLDER: &str = "runs";

/// How large a log or crash report may be to be read.
const MOST: u64 = 8 * 1024 * 1024;

/// A run of the app, known for good by its process number and when it started, in microseconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub pid: u32,
    pub started: u64,
}

impl Run {
    pub fn me() -> Option<Run> {
        let pid = std::process::id();
        Some(Run {
            pid,
            started: ide_core::system::start_time(pid)?,
        })
    }

    pub fn alive(self) -> bool {
        ide_core::system::start_time(self.pid) == Some(self.started)
    }

    fn file_name(self) -> String {
        format!("{}-{}", self.pid, self.started)
    }

    fn from_file_name(name: &str) -> Option<Run> {
        let (pid, started) = name.split_once('-')?;
        Some(Run {
            pid: pid.parse().ok()?,
            started: started.parse().ok()?,
        })
    }

    fn started_seconds(self) -> i64 {
        i64::try_from(self.started / 1_000_000).unwrap_or(i64::MAX)
    }
}

pub fn folder() -> PathBuf {
    ide_core::paths::data_dir().join(FOLDER)
}

/// Marks `me` as running in `folder` and takes the marks of runs that are gone, oldest first.
pub fn begin(folder: &Path, me: Run) -> io::Result<Vec<Run>> {
    begin_with(folder, me, Run::alive)
}

/// What is reported when the mark of a run that is gone stays, so that its end is told late or again.
const TAKING: &str = "taking the mark of an earlier run";

fn begin_with(folder: &Path, me: Run, alive: impl Fn(Run) -> bool) -> io::Result<Vec<Run>> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(me.file_name()), b"")?;
    let mut left = Vec::new();
    for mark in ide_core::atomic_write::entries(folder)? {
        let Some(run) = mark.file_name().and_then(OsStr::to_str).and_then(Run::from_file_name) else {
            continue;
        };
        if run == me || alive(run) {
            continue;
        }
        // Renaming is atomic, so of two launches that find the same mark only one takes it.
        let taken = folder.join(format!("{}.taken-{}", run.file_name(), me.pid));
        if unless_missing(TAKING, &mark, std::fs::rename(&mark, &taken)).is_some() {
            unless_missing(TAKING, &taken, std::fs::remove_file(&taken));
            left.push(run);
        }
    }
    left.sort_by_key(|run| run.started);
    Ok(left)
}

/// Removes the mark of `me`, as a normal quit does.
pub fn end(folder: &Path, me: Run) -> io::Result<()> {
    match std::fs::remove_file(folder.join(me.file_name())) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        ended => ended,
    }
}

/// The text the panic hook gives `app.log` for a panic at `location` with `message`, which names the process, so that
/// a report finds the panics of one run among those of other instances.
pub fn panic_detail(location: &str, message: &str) -> String {
    format!("process {}: {location}: {message}", std::process::id())
}

/// Where a report looks.
#[derive(Debug, Clone)]
pub struct Sources {
    /// The log folder with `app.log`.
    pub logs: PathBuf,
    /// The folder macOS writes crash reports to.
    pub crash_reports: PathBuf,
    /// The name of the app's program, which starts its crash reports' names.
    pub program: String,
    /// The user's home folder, which the report writes as `~`.
    pub home: PathBuf,
}

impl Sources {
    pub fn of_app() -> Sources {
        let home = ide_core::paths::home();
        let program = std::env::current_exe()
            .ok()
            .and_then(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or_default();
        Sources {
            logs: ide_core::paths::logs_dir(),
            crash_reports: home.join("Library/Logs/DiagnosticReports"),
            program,
            home,
        }
    }
}

/// The report of `run`, which ended without quitting: its last panic and the head and crashed thread of its crash
/// report, secrets masked; `None` when it left neither.
pub fn report(run: Run, sources: &Sources) -> Option<String> {
    let panic = last_panic(&sources.logs, run);
    let crash = crash_report(sources, run);
    if panic.is_none() && crash.is_none() {
        return None;
    }
    let started = std::time::UNIX_EPOCH + std::time::Duration::from_micros(run.started);
    let mut text = format!(
        "The run of process {} that started at {} ended without quitting.\n",
        run.pid,
        crate::app_log::local_time(started)
    );
    if let Some(panic) = panic {
        text.push_str(&format!("\nLast panic:\n{panic}\n"));
    }
    if let Some((name, excerpt)) = crash {
        text.push_str(&format!("\nCrash report {name}:\n{excerpt}"));
    }
    Some(clean(&text, &sources.home))
}

/// `text` with its secrets masked and the home folder written as `~`.
fn clean(text: &str, home: &Path) -> String {
    let masked = ide_core::redact::redact(text);
    let home = home.to_string_lossy();
    if home.len() > 1 {
        masked.replace(home.as_ref(), "~")
    } else {
        masked.into_owned()
    }
}

/// The last line `app.log` or the older `app.log.1` in `logs` holds of a panic of `run`.
fn last_panic(logs: &Path, run: Run) -> Option<String> {
    let older = logs.join(format!("{}.1", crate::app_log::NAME));
    let newer = logs.join(crate::app_log::NAME);
    [newer, older].iter().find_map(|log| {
        let text = small_file::read_to_string(log, MOST, Links::Refuse);
        last_panic_in(
            &unless_missing("looking for the panic of an earlier run", log, text)?,
            run,
        )
    })
}

fn last_panic_in(text: &str, run: Run) -> Option<String> {
    let marker = format!("panic: process {}: ", run.pid);
    text.lines()
        .rev()
        .find(|line| {
            let Some((time, rest)) = line.split_once(' ') else {
                return false;
            };
            // A second's slack, as the log's times are whole seconds and the start is not.
            rest.starts_with(&marker)
                && parse_time(time).is_some_and(|at| at >= run.started_seconds().saturating_sub(1))
        })
        .map(str::to_string)
}

/// The seconds since 1970 of a time as `app.log` writes it, such as `2026-12-12T14:03:05+01:00` or `@1765545785`.
fn parse_time(text: &str) -> Option<i64> {
    if let Some(seconds) = text.strip_prefix('@') {
        return seconds.parse().ok();
    }
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    if text.len() != "2026-12-12T14:03:05+01:00".len() {
        return None;
    }
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let sign = match text.get(19..20)? {
        "+" => 1,
        "-" => -1,
        _ => return None,
    };
    let offset = sign * (number(20..22)? * 3600 + number(23..25)? * 60);
    let days = days_since_1970(year, month, day);
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

/// The days from 1970-01-01 to the given day of the proleptic Gregorian calendar.
fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let from_march = (month + 9) % 12;
    let of_year = (153 * from_march + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_cycle - 719_468
}

/// What is reported when a crash report of macOS cannot be looked at.
const REPORTS: &str = "looking for a crash report";

/// The name and excerpt of the crash report macOS wrote for `run`, if there is one.
fn crash_report(sources: &Sources, run: Run) -> Option<(String, String)> {
    if sources.program.is_empty() {
        return None;
    }
    let prefix = format!("{}-", sources.program);
    let since = std::time::UNIX_EPOCH + std::time::Duration::from_secs(run.started / 1_000_000);
    let reports = ide_core::atomic_write::entries(&sources.crash_reports);
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> =
        unless_missing(REPORTS, &sources.crash_reports, reports)?
            .into_iter()
            .filter(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with(&prefix) && name.ends_with(".ips")
            })
            .filter_map(|path| {
                let modified = path.symlink_metadata().and_then(|meta| meta.modified());
                Some((unless_missing(REPORTS, &path, modified)?, path))
            })
            .filter(|(modified, _)| *modified >= since)
            .collect();
    candidates.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    candidates.into_iter().find_map(|(_, path)| {
        let text = small_file::read_to_string(&path, MOST, Links::Refuse);
        let excerpt = ips::excerpt(&unless_missing(REPORTS, &path, text)?, run.pid).unwrap_or_else(|error| {
            ide_core::diag::report(REPORTS, format_args!("{}: {error}", path.display()));
            None
        })?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        Some((name, excerpt))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pid: u32, started: u64) -> Run {
        Run { pid, started }
    }

    #[test]
    fn two_running_instances_leave_each_other_alone() {
        let folder = ide_core::testing::scratch("runs-two");
        let (first, second) = (run(100, 1), run(200, 2));
        let alive = |r: Run| r == first || r == second;
        assert_eq!(begin_with(&folder, first, alive).unwrap(), []);
        assert_eq!(begin_with(&folder, second, alive).unwrap(), []);
        end(&folder, first).unwrap();
        let names: Vec<_> = std::fs::read_dir(&*folder)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from("200-2")], "the second's mark stays");
    }

    #[test]
    fn a_stale_mark_is_taken_by_one_launch_only() {
        let folder = ide_core::testing::scratch("runs-stale");
        let gone = run(300, 3);
        std::fs::write(folder.join(gone.file_name()), b"").unwrap();
        std::fs::write(folder.join("not a mark"), b"").unwrap();
        let (first, second) = (run(100, 10), run(200, 20));
        let alive = |r: Run| r == first || r == second;
        assert_eq!(begin_with(&folder, first, alive).unwrap(), [gone]);
        assert_eq!(begin_with(&folder, second, alive).unwrap(), [], "already taken");
        assert!(!folder.join(gone.file_name()).exists());
    }

    #[test]
    fn a_mark_whose_number_was_handed_out_again_counts_as_gone() {
        let folder = ide_core::testing::scratch("runs-reused");
        let earlier = run(100, 1);
        std::fs::write(folder.join(earlier.file_name()), b"").unwrap();
        let me = run(100, 9);
        assert_eq!(begin_with(&folder, me, |r| r == me).unwrap(), [earlier]);
    }

    #[test]
    fn ending_twice_is_no_error() {
        let folder = ide_core::testing::scratch("runs-end");
        let me = run(1, 1);
        begin_with(&folder, me, |_| true).unwrap();
        end(&folder, me).unwrap();
        end(&folder, me).unwrap();
    }

    #[test]
    fn times_of_the_log_read_back_to_their_second() {
        assert_eq!(parse_time("1970-01-01T00:00:00+00:00"), Some(0));
        assert_eq!(parse_time("2026-12-12T14:03:05+01:00"), Some(1_797_080_585));
        assert_eq!(parse_time("2026-12-12T08:03:05-05:00"), Some(1_797_080_585));
        assert_eq!(parse_time("2024-02-29T00:00:00+00:00"), Some(1_709_164_800));
        assert_eq!(parse_time("@42"), Some(42));
        assert_eq!(parse_time("yesterday"), None);
        let now = std::time::SystemTime::now();
        let seconds = now.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        assert_eq!(
            parse_time(&crate::app_log::local_time(now)),
            i64::try_from(seconds).ok()
        );
    }

    #[test]
    fn the_last_panic_is_of_the_run_and_not_of_another_instance_or_an_earlier_run() {
        let me = run(42, 1_797_080_585_000_000);
        let log = "\
2026-12-12T14:03:00+01:00 panic: process 42: early.rs:1:1: from an earlier run with the same number
2026-12-12T14:03:06+01:00 panic: process 42: a.rs:1:1: first
2026-12-12T14:03:07+01:00 main thread: held up input for 80 ms
2026-12-12T14:03:08+01:00 panic: process 42: b.rs:2:2: second
2026-12-12T14:03:09+01:00 panic: process 7: c.rs:3:3: another instance
";
        assert_eq!(
            last_panic_in(log, me).as_deref(),
            Some("2026-12-12T14:03:08+01:00 panic: process 42: b.rs:2:2: second")
        );
        assert_eq!(last_panic_in(log, run(42, 1_797_080_600_000_000)), None);
    }

    #[test]
    fn a_report_takes_the_older_log_and_the_matching_crash_report_and_masks_secrets() {
        let dir = ide_core::testing::scratch("unclean-report");
        let (logs, reports) = (dir.join("logs"), dir.join("reports"));
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::create_dir_all(&reports).unwrap();
        let me = run(4242, 0);
        std::fs::write(
            logs.join("app.log.1"),
            format!(
                "1970-01-01T00:00:01+00:00 panic: process 4242: src/a.rs:1:1: token=hunter2hunter2 in {}/secret\n",
                dir.display()
            ),
        )
        .unwrap();
        std::fs::write(logs.join("app.log"), "1970-01-01T00:00:02+00:00 settings: fine\n").unwrap();
        std::fs::write(reports.join("Dango-2026-12-12-140305.ips"), ips::tests::REPORT).unwrap();
        std::fs::write(reports.join("Other-2026-12-12-140305.ips"), ips::tests::REPORT).unwrap();
        let sources = Sources {
            logs,
            crash_reports: reports,
            program: "Dango".into(),
            home: dir.to_path_buf(),
        };
        let text = report(me, &sources).unwrap();
        assert!(text.contains("src/a.rs:1:1"), "{text}");
        assert!(!text.contains("hunter2"), "{text}");
        assert!(
            text.contains("~/secret") && !text.contains(&dir.display().to_string()),
            "{text}"
        );
        assert!(text.contains("Crash report Dango-2026-12-12-140305.ips"), "{text}");
        assert!(text.contains("EXC_BAD_ACCESS"), "{text}");
        assert!(!text.contains("not the crashed thread"), "{text}");
        assert_eq!(text.matches("Crash report").count(), 1, "{text}");
        assert_eq!(report(run(1, 0), &sources), None, "another run left nothing");
    }
}
