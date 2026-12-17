//! `app.log` in the log folder: every report of the app's diagnostics hook as a line with its local time, so a user
//! can hand over what went wrong after the system log has dropped it.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// The log's name in the log folder.
pub const NAME: &str = "app.log";
/// How large the log grows before it starts anew, its lines so far kept as `app.log.1`.
const MOST: u64 = 1024 * 1024;

/// Adds the report that `what` failed with `detail` to `app.log` in the log folder; a failure is dropped, as there is
/// nowhere left to report it.
pub fn append(what: &str, detail: &str) {
    append_in(&crate::paths::logs_dir(), SystemTime::now(), what, detail, MOST);
}

fn append_in(dir: &Path, at: SystemTime, what: &str, detail: &str, most: u64) {
    let _ = crate::log_file::append(&dir.join(NAME), &line(at, what, detail), most);
}

/// The report as a line: the local time in ISO 8601 with its offset, then `what: detail`, newlines folded to spaces.
fn line(at: SystemTime, what: &str, detail: &str) -> String {
    let text = format!("{} {what}: {detail}", local_time(at));
    text.replace(['\n', '\r'], " ")
}

/// `seconds` since 1970 broken down in the user's time zone by `localtime_r`; none where it cannot.
pub fn local_tm(seconds: u64) -> Option<libc::tm> {
    let seconds = libc::time_t::try_from(seconds).unwrap_or(0);
    // SAFETY: An all-zero `tm` is a valid value of the plain C struct, which `localtime_r` overwrites.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: Both pointers are to live locals of the right types for the call, which keeps neither.
    let filled = unsafe { libc::localtime_r(&raw const seconds, &raw mut tm) };
    (!filled.is_null()).then_some(tm)
}

/// `at` in the user's time zone, such as `2026-12-12T14:03:05+01:00`.
pub(crate) fn local_time(at: SystemTime) -> String {
    let seconds = at.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let Some(tm) = local_tm(seconds) else {
        return format!("@{seconds}");
    };
    let offset = tm.tm_gmtoff / 60;
    let sign = if offset < 0 { '-' } else { '+' };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        offset.abs() / 60,
        offset.abs() % 60,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_holds_the_local_time_and_the_report_on_one_line() {
        let line = line(UNIX_EPOCH, "reading a frame", "two\nlines");
        let (time, rest) = line.split_once(' ').unwrap();
        assert_eq!(rest, "reading a frame: two lines");
        assert_eq!(time.len(), "1970-01-01T00:00:00+00:00".len(), "{time}");
        assert_eq!(&time[10..11], "T");
        assert!(matches!(&time[19..20], "+" | "-"), "{time}");
        assert_eq!(&time[22..23], ":");
    }

    #[test]
    fn the_log_moves_aside_once_it_is_large() {
        let dir = crate::testing::scratch("app-log");
        append_in(&dir, UNIX_EPOCH, "first", "one", 40);
        append_in(&dir, UNIX_EPOCH, "second", "two", 40);
        let log = std::fs::read_to_string(dir.join(NAME)).unwrap();
        assert_eq!(log.lines().count(), 2, "{log}");
        append_in(&dir, UNIX_EPOCH, "third", "three", 40);
        let older = std::fs::read_to_string(dir.join("app.log.1")).unwrap();
        assert!(older.contains("first: one") && older.contains("second: two"), "{older}");
        let log = std::fs::read_to_string(dir.join(NAME)).unwrap();
        assert!(log.ends_with(" third: three\n") && log.lines().count() == 1, "{log}");
    }
}
