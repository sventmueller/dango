//! Codex's log database and the daemon's pid file as Codex 0.172 writes them, with anonymised lines of its Remote
//! Control connection.
#![expect(clippy::panic, reason = "test support: a failure is the test's report")]

use std::path::Path;

use rusqlite::{Connection, params};
use serde_json::json;

/// The log's schema as Codex 0.172 creates it.
const SCHEMA: &str = "CREATE TABLE logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts INTEGER NOT NULL,
    ts_nanos INTEGER NOT NULL,
    level TEXT NOT NULL,
    target TEXT NOT NULL,
    feedback_log_body TEXT,
    module_path TEXT,
    file TEXT,
    line INTEGER,
    thread_id TEXT,
    process_uuid TEXT,
    estimated_bytes INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_logs_ts ON logs(ts DESC, ts_nanos DESC, id DESC);
CREATE INDEX idx_logs_thread_id ON logs(thread_id);
CREATE INDEX idx_logs_thread_id_ts ON logs(thread_id, ts DESC, ts_nanos DESC, id DESC);
CREATE INDEX idx_logs_process_uuid_threadless_ts ON logs(process_uuid, ts DESC, ts_nanos DESC, id DESC)
WHERE thread_id IS NULL;";

const WEBSOCKET: &str = "codex_app_server_transport::transport::remote_control::websocket";
const WEBSOCKET_FILE: &str = "app-server-transport/src/transport/remote_control/websocket.rs";
const URL: &str = "wss://chatgpt.com/backend-api/wham/remote/control/server";
const SERVER: &str = "installation_id=00000000-0000-4000-8000-000000000000 server_name=Mac";
const IDS: &str = "server_id=Some(\"srv_e_0000\") environment_id=Some(\"env_e_0000\")";

/// Codex's log in a Codex folder; the connection stays open, so the lines wait in the write-ahead log as while the
/// daemon runs.
pub struct CodexLog {
    db: Connection,
}

impl CodexLog {
    /// Writes the pid file of the daemon `pid`, started at `started` in Unix seconds, and an empty log into `home`.
    pub fn new(home: &Path, pid: u32, started: i64) -> CodexLog {
        let daemon = home.join("app-server-daemon");
        std::fs::create_dir_all(&daemon).unwrap_or_else(|e| panic!("{}: {e}", daemon.display()));
        let identity = json!({"pid": pid, "processStartTime": "Fri Nov 27 00:29:49 2026",
                              "processIdentity": {"bootId": "00000000-0000-4000-8000-000000000000",
                                                  "uniqueId": 1, "startSeconds": started, "startMicroseconds": 0}});
        std::fs::write(daemon.join("daemon.pid"), identity.to_string()).unwrap_or_else(|e| panic!("daemon.pid: {e}"));
        let db = Connection::open(home.join("logs_2.sqlite")).unwrap_or_else(|e| panic!("logs_2.sqlite: {e}"));
        db.execute_batch(&format!("PRAGMA journal_mode = WAL; {SCHEMA}"))
            .unwrap_or_else(|e| panic!("the log's schema: {e}"));
        CodexLog { db }
    }

    /// The process `pid` changed its Remote Control status at `ts`.
    pub fn status(&self, pid: u32, ts: i64, from: &str, to: &str) {
        let line = format!(
            "remote control websocket status changed previous_status={from} next_status={to} \
             previous_environment_id=Some(\"env_e_0000\") next_environment_id=Some(\"env_e_0000\") {SERVER}"
        );
        self.line(pid, ts, "INFO", 350, &line);
        let source = (
            "codex_app_server::outgoing_message",
            "app-server/src/outgoing_message.rs",
            937,
        );
        self.write(
            pid,
            ts,
            "TRACE",
            source,
            "app-server event: remoteControl/status/changed targeted_connections=1",
        );
    }

    /// The process `pid` reached OpenAI at `ts`.
    pub fn connected(&self, pid: u32, ts: i64) {
        self.connecting(pid, ts);
        let line = format!(
            "connected to app-server remote control websocket websocket_url={URL} {SERVER} {IDS} \
             subscribe_cursor_present=true response_headers=request-id: <none>, cf-ray: 0000-FRA"
        );
        self.line(pid, ts, "INFO", 788, &line);
    }

    /// OpenAI refused the process `pid` at `ts` because another app-server holds the Mac's Remote Control.
    pub fn refused(&self, pid: u32, ts: i64) {
        self.failed(
            pid,
            ts,
            "HTTP error: 409 Conflict, request-id: 00000000-0000-4000-8000-000000000001, cf-ray: 0000-FRA, \
             body: {\"detail\":\"Remote app server already online\"}",
        );
    }

    /// The process `pid` did not reach OpenAI at `ts`, for `error`.
    pub fn failed(&self, pid: u32, ts: i64, error: &str) {
        self.connecting(pid, ts);
        let line = format!(
            "failed to connect to app-server remote control websocket websocket_url={URL} {SERVER} \
             error=failed to connect app-server remote control websocket `{URL}`: {error} error_kind=Other \
             reconnect_attempt=1 reconnect_delay=3.514915884s has_enrollment=true {IDS} subscribe_cursor_present=false"
        );
        self.line(pid, ts, "WARN", 829, &line);
    }

    fn connecting(&self, pid: u32, ts: i64) {
        let line = format!(
            "connecting to app-server remote control websocket websocket_url={URL} {SERVER} reconnect_attempt=1 \
             has_enrollment=true {IDS} subscribe_cursor_present=true app_server_client_name=None"
        );
        self.line(pid, ts, "INFO", 731, &line);
    }

    fn line(&self, pid: u32, ts: i64, level: &str, line: u32, body: &str) {
        self.write(pid, ts, level, (WEBSOCKET, WEBSOCKET_FILE, line), body);
    }

    /// A line of the process `pid` at `ts` from `source`: its target, file and line in Codex.
    fn write(&self, pid: u32, ts: i64, level: &str, source: (&str, &str, u32), body: &str) {
        let (target, file, line) = source;
        self.db
            .execute(
                "INSERT INTO logs (ts, ts_nanos, level, target, feedback_log_body, module_path, file, line, \
                 thread_id, process_uuid, estimated_bytes) VALUES (?1, 0, ?2, ?3, ?4, ?3, ?5, ?6, NULL, ?7, ?8)",
                params![
                    ts,
                    level,
                    target,
                    body,
                    file,
                    line,
                    format!("pid:{pid}:00000000-0000-4000-8000-{pid:012}"),
                    i64::try_from(body.len()).unwrap_or(i64::MAX)
                ],
            )
            .unwrap_or_else(|e| panic!("a line of the log: {e}"));
    }
}
