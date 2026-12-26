//! The app's own logs in its log folder, such as `panics.log` and `stops.log`: readable by the user alone, and started
//! anew once large, keeping one older log.

use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// The permissions of a log: the user reads and writes it, nobody else.
const MODE: u32 = 0o600;

/// Adds `line` and a newline to the log at `path`, first moving a log of `most` bytes or more to `<name>.1`; a log an
/// older version left readable by others is restricted to the user before.
pub fn append(path: &Path, line: &str, most: u64) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let log = match std::fs::metadata(path) {
        Ok(log) => Some(log),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    if let Some(log) = log {
        if log.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(MODE))?;
        }
        if log.len() >= most {
            let mut older = path.as_os_str().to_owned();
            older.push(".1");
            std::fs::rename(path, older)?;
        }
    }
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(MODE)
        .open(path)?;
    log.write_all(format!("{line}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn the_log_starts_anew_when_it_is_large_and_keeps_one_older_log() {
        let dir = ide_core::testing::scratch("log-file");
        let log = dir.join("logs").join("some.log");
        append(&log, "one", 8).unwrap();
        append(&log, "two", 8).unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "one\ntwo\n");
        append(&log, "three", 8).unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "three\n");
        assert_eq!(
            std::fs::read_to_string(dir.join("logs/some.log.1")).unwrap(),
            "one\ntwo\n"
        );
        append(&log, "four", 8).unwrap();
        append(&log, "five", 8).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("logs/some.log.1")).unwrap(),
            "three\nfour\n"
        );
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "five\n");
        assert_eq!(mode(&log), MODE);
        assert_eq!(mode(&dir.join("logs/some.log.1")), MODE);
    }

    #[test]
    fn a_log_readable_by_others_is_restricted_to_the_user() {
        let dir = ide_core::testing::scratch("log-file-mode");
        let log = dir.join("older.log");
        std::fs::write(&log, "kept\n").unwrap();
        std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o644)).unwrap();
        append(&log, "new", 1024).unwrap();
        assert_eq!(mode(&log), MODE);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "kept\nnew\n");
    }
}
