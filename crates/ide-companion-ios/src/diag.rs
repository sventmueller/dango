//! The diagnostic log (E422): what became of each command, by its id and without its content, in a file with the app's
//! data that keeps only the last [`MOST`] lines and that the settings share.

use std::path::Path;
#[cfg(target_os = "ios")]
use std::path::PathBuf;

/// The most lines the log keeps.
#[cfg(target_os = "ios")]
const MOST: usize = 1000;

/// Where the log is kept: with the app's data, which iOS does not clear like its caches.
#[cfg(target_os = "ios")]
pub(crate) fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/diagnostics.log"))
}

/// Notes that `event` happened to command `id`; `event` is a fixed word, so no content of the user's reaches the log.
#[cfg(target_os = "ios")]
pub(crate) fn note(id: &str, event: &'static str) {
    let Some(path) = path() else { return };
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let offset = crate::clock::offset_ms();
    let line = format!("{} {}\t{offset:+.0} ms\t{}\t{event}", iso(ms), ms, clean(id));
    if let Err(why) = append(&path, &line, MOST) {
        eprintln!("companion: diagnostic log not written: {why}");
    }
}

/// Appends `line` to the log at `path`, keeping its last `most` lines; the file is replaced whole, so a crash leaves
/// the old one.
fn append(path: &Path, line: &str, most: usize) -> std::io::Result<()> {
    let old = std::fs::read_to_string(path).unwrap_or_default();
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let next = path.with_extension("log.new");
    std::fs::write(&next, appended(&old, line, most))?;
    std::fs::rename(next, path)
}

/// `old` with `line` added, without the lines before the last `most`.
fn appended(old: &str, line: &str, most: usize) -> String {
    let lines: Vec<&str> = old.lines().chain(std::iter::once(line)).collect();
    let start = lines.len().saturating_sub(most);
    let mut text = lines[start..].join("\n");
    text.push('\n');
    text
}

/// `id` with nothing that could break a line or a column.
fn clean(id: &str) -> String {
    id.chars().filter(|c| !c.is_control()).take(80).collect()
}

/// `ms` since 1970 as an ISO 8601 time in UTC.
fn iso(ms: u128) -> String {
    let seconds = ms / 1000;
    let (days, of_day) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil(i64::try_from(days).unwrap_or(0));
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60,
        ms % 1000
    )
}

/// The date `days` after 1970-01-01, after Howard Hinnant's `civil_from_days`.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_keeps_its_last_lines() {
        assert_eq!(appended("", "a", 3), "a\n");
        assert_eq!(appended("a\nb\nc\n", "d", 3), "b\nc\nd\n");
        assert_eq!(appended("a\nb\nc\nd\ne\n", "f", 2), "e\nf\n");
    }

    #[test]
    fn an_id_cannot_break_the_log_and_times_read_as_utc() {
        assert_eq!(clean("abc\n\tdef"), "abcdef");
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_766_000_000_123), "2025-12-17T19:33:20.123Z");
        assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn the_file_is_replaced_whole() {
        let folder = std::env::temp_dir().join(format!("diag-{}", std::process::id()));
        let path = folder.join("diagnostics.log");
        append(&path, "one", 2).unwrap();
        append(&path, "two", 2).unwrap();
        append(&path, "three", 2).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\nthree\n");
        assert!(!path.with_extension("log.new").exists());
        let _ = std::fs::remove_dir_all(folder);
    }
}
