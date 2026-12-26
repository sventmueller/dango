//! Why the shared server has no connection to OpenAI, from the log every app-server of the Mac writes into Codex's
//! folder; the daemon's Remote Control status says only `errored`.

use std::path::Path;
use std::time::Duration;

use ide_agent_core::json::{lenient, object, read};
use ide_core::diag::{report, unless_missing};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;

use super::Failure;

/// Codex's log database, as Codex 0.172 names it.
const DATABASE: &str = "logs_2.sqlite";

/// The file in which the daemon names its process, beside its settings.
const PID_FILE: &str = "app-server-daemon/daemon.pid";

/// The largest pid file read; Codex writes a few hundred bytes.
const PID_FILE_LIMIT: u64 = 64 * 1024;

/// How long a read waits for a lock that a writer of the log holds.
const BUSY: Duration = Duration::from_millis(500);

/// The text of the daemon's latest attempt to reach OpenAI, connected or failed.
const LAST_ATTEMPT: &str = "SELECT feedback_log_body FROM logs \
     WHERE process_uuid LIKE ?1 AND ts >= ?2 AND target LIKE '%remote_control%' \
     AND (feedback_log_body LIKE 'connected to %' OR feedback_log_body LIKE 'failed to connect%') \
     ORDER BY id DESC LIMIT 1";

/// Why the daemon in `home` failed the last time it tried to reach OpenAI; `None` when it connected since, its log
/// holds no attempt of it yet, or the log or the pid file cannot be read as Codex writes them, which is reported. This
/// waits for the database, so it runs off the main thread.
pub(crate) fn failure(home: &Path) -> Option<Failure> {
    let (pid, started) = daemon(home)?;
    let path = home.join(DATABASE);
    if !path.is_file() {
        return None;
    }
    let line = last_attempt(&path, pid, started)
        .inspect_err(|error| report("reading why Codex's shared server has no connection", error))
        .ok()??;
    line.starts_with("failed").then(|| failure_of(&line))
}

/// What the log at `path` says of the latest attempt of the process `pid`, which began at `started`.
fn last_attempt(path: &Path, pid: u32, started: i64) -> rusqlite::Result<Option<String>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(BUSY)?;
    db.query_row(LAST_ATTEMPT, params![format!("pid:{pid}:%"), started], |row| row.get(0))
        .optional()
}

/// The daemon's process id and when it started, in Unix seconds, since another process may have had the id before.
fn daemon(home: &Path) -> Option<(u32, i64)> {
    let what = "reading the process of Codex's shared server";
    let path = home.join(PID_FILE);
    let bytes = std::fs::metadata(&path).and_then(|meta| {
        if meta.is_file() && meta.len() <= PID_FILE_LIMIT {
            std::fs::read(&path)
        } else {
            Err(std::io::Error::other("no file of Codex's"))
        }
    });
    let file: PidFile = match serde_json::from_slice::<Value>(&unless_missing(what, &path, bytes)?) {
        Ok(file) => read(&file),
        Err(error) => {
            report(what, error);
            return None;
        }
    };
    let Some(pid) = file.pid.and_then(|pid| u32::try_from(pid).ok()) else {
        report(what, "the file names no process");
        return None;
    };
    Some((pid, file.process_identity.start_seconds.unwrap_or(0)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PidFile {
    #[serde(default, deserialize_with = "lenient")]
    pid: Option<u64>,
    #[serde(default, deserialize_with = "object")]
    process_identity: ProcessIdentity,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProcessIdentity {
    /// Unix seconds.
    #[serde(default, deserialize_with = "lenient")]
    start_seconds: Option<i64>,
}

/// What a failed attempt's line says. OpenAI answers `409 Conflict` with "Remote app server already online" while
/// another app-server enrolled for the same Mac holds the connection.
fn failure_of(line: &str) -> Failure {
    if line.contains("409 Conflict") || line.contains("Remote app server already online") {
        Failure::Taken
    } else {
        Failure::Unknown
    }
}

#[cfg(test)]
mod tests {
    use crate::test_server::CodexLog;

    use super::*;

    const DAEMON: u32 = 4242;
    const APP: u32 = 777;
    const STARTED: i64 = 1_795_000_000;

    #[test]
    fn the_daemons_last_attempt_tells_a_taken_remote_control_apart() {
        let home = ide_core::testing::scratch("codex-daemon-log");
        assert_eq!(failure(&home), None, "no pid file and no log");
        let log = CodexLog::new(&home, DAEMON, STARTED);
        assert_eq!(failure(&home), None, "no attempt yet");
        log.refused(DAEMON, STARTED - 60);
        assert_eq!(failure(&home), None, "an earlier process with the daemon's id");
        log.connected(DAEMON, STARTED + 1);
        assert_eq!(failure(&home), None);
        log.status(DAEMON, STARTED + 2, "Connecting", "Errored");
        log.refused(DAEMON, STARTED + 2);
        assert_eq!(failure(&home), Some(Failure::Taken));
        log.connected(APP, STARTED + 3);
        assert_eq!(
            failure(&home),
            Some(Failure::Taken),
            "the ChatGPT app's server, which holds the connection, does not count"
        );
        log.connected(DAEMON, STARTED + 4);
        assert_eq!(failure(&home), None);
        log.failed(DAEMON, STARTED + 5, "IO error: Connection reset by peer (os error 54)");
        assert_eq!(failure(&home), Some(Failure::Unknown));
    }

    #[test]
    fn a_log_or_pid_file_of_another_shape_names_no_reason() {
        let home = ide_core::testing::scratch("codex-daemon-log-shape");
        std::fs::create_dir_all(home.join("app-server-daemon")).unwrap();
        std::fs::write(home.join(PID_FILE), br#"{"pid": 4242}"#).unwrap();
        let db = Connection::open(home.join(DATABASE)).unwrap();
        db.execute_batch("CREATE TABLE logs (id INTEGER PRIMARY KEY, ts INTEGER, message TEXT);")
            .unwrap();
        assert_eq!(failure(&home), None, "a table without the columns read");
        drop(db);
        std::fs::write(home.join(PID_FILE), b"4242").unwrap();
        assert_eq!(daemon(&home), None, "a pid file that is not JSON");
        std::fs::write(home.join(PID_FILE), br#"{"pid": 4242}"#).unwrap();
        assert_eq!(
            daemon(&home),
            Some((4242, 0)),
            "no start time keeps every row of the id"
        );
        std::fs::write(
            home.join(PID_FILE),
            br#"{"pid": 4242, "processIdentity": {"startSeconds": 1795000000}}"#,
        )
        .unwrap();
        assert_eq!(daemon(&home), Some((4242, 1_795_000_000)));
        std::fs::write(
            home.join(PID_FILE),
            br#"{"pid": 4242, "processIdentity": {"startSeconds": "1"}}"#,
        )
        .unwrap();
        assert_eq!(daemon(&home), Some((4242, 0)), "a start time of another type");
        std::fs::write(home.join(PID_FILE), br#"{"pid": 4242, "processIdentity": [1]}"#).unwrap();
        assert_eq!(daemon(&home), Some((4242, 0)), "an identity of another shape");
        for odd in [
            &br#"{"pid": "4242"}"#[..],
            br#"{"pid": 4294967296}"#,
            br#"{"pid": 1.0}"#,
            b"[4242]",
        ] {
            std::fs::write(home.join(PID_FILE), odd).unwrap();
            assert_eq!(daemon(&home), None, "{}", String::from_utf8_lossy(odd));
        }
        std::fs::remove_file(home.join(PID_FILE)).unwrap();
        std::fs::create_dir(home.join(PID_FILE)).unwrap();
        assert_eq!(daemon(&home), None, "a folder in the pid file's place");
    }
}
