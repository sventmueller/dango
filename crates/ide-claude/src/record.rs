//! The recording of a session's traffic with the CLI, which the user switches on to diagnose a problem (E300): every
//! line to its input and from its output as one JSON object per line in a file of the session's own. It holds
//! prompts, code and file contents, so it stays in the log folder, is capped in size and removed after a week.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_core::LockIgnoringPoison;
use ide_core::diag::unless_missing;

/// The recordings' folder in the log folder.
pub const FOLDER: &str = "agent-traffic";
/// How large one recording grows before it stops.
const MOST: u64 = 50 * 1024 * 1024;
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    /// From the CLI.
    In,
    /// To the CLI.
    Out,
}

/// A recording file, shared by the threads that write to and read from the CLI.
pub(crate) struct Recorder {
    file: Mutex<Open>,
}

struct Open {
    /// `None` once the recording reached its cap or a write failed.
    file: Option<std::fs::File>,
    written: u64,
    most: u64,
}

impl Recorder {
    /// The recording `name` in `dir`, continued where a resumed session's recording left off; `None`, reported, when
    /// it cannot be opened.
    pub(crate) fn open(dir: &Path, name: &str) -> Option<Arc<Recorder>> {
        Self::open_capped(dir, name, MOST)
    }

    fn open_capped(dir: &Path, name: &str, most: u64) -> Option<Arc<Recorder>> {
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let opened = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .mode(0o600)
                    .open(dir.join(format!("{name}.ndjson")))
            })
            .and_then(|file| Ok((file.metadata()?.len(), file)));
        match opened {
            Ok((written, file)) => Some(Arc::new(Recorder {
                file: Mutex::new(Open {
                    file: Some(file),
                    written,
                    most,
                }),
            })),
            Err(error) => {
                ide_core::diag::report("claude: opening the traffic recording", error);
                None
            }
        }
    }

    /// Adds `frame`, which went the way `dir` says, unless the recording stopped.
    pub(crate) fn record(&self, dir: Direction, frame: &str) {
        let at = millis(SystemTime::now());
        let frame = frame.trim_end_matches(['\n', '\r']);
        let dir = match dir {
            Direction::In => "in",
            Direction::Out => "out",
        };
        let mut line = serde_json::json!({ "at": at, "dir": dir, "frame": frame }).to_string();
        line.push('\n');
        let mut open = self.file.lock_ignoring_poison();
        let Open { file, written, most } = &mut *open;
        let Some(writing) = file.as_mut() else {
            return;
        };
        if *written + line.len() as u64 > *most {
            let marker = serde_json::json!({ "at": at, "capped": *most }).to_string();
            if let Err(error) = writing.write_all(format!("{marker}\n").as_bytes()) {
                ide_core::diag::report("claude: ending the traffic recording at its limit", error);
            }
            *file = None;
            return;
        }
        match writing.write_all(line.as_bytes()) {
            Ok(()) => *written += line.len() as u64,
            Err(error) => {
                ide_core::diag::report("claude: writing the traffic recording", error);
                *file = None;
            }
        }
    }
}

/// What a report of a failed pruning names.
const PRUNING: &str = "claude: removing old traffic recordings";

/// Removes the recordings in `dir` older than a week.
pub fn prune(dir: &Path) {
    prune_at(dir, SystemTime::now(), KEPT);
}

fn prune_at(dir: &Path, now: SystemTime, kept: Duration) {
    let Some(entries) = unless_missing(PRUNING, dir, std::fs::read_dir(dir)) else {
        return;
    };
    for entry in entries {
        let Some(entry) = unless_missing(PRUNING, dir, entry) else {
            continue;
        };
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "ndjson") {
            continue;
        }
        let modified = entry.metadata().and_then(|meta| meta.modified());
        let modified = unless_missing(PRUNING, &path, modified);
        if modified.is_some_and(|at| now.duration_since(at).is_ok_and(|age| age > kept)) {
            unless_missing(PRUNING, &path, std::fs::remove_file(&path));
        }
    }
}

/// The name of a recording whose session has no id yet: the launch's time.
pub(crate) fn launch_name() -> String {
    format!("launch-{}", millis(SystemTime::now()))
}

fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// The CLI's input, recording each complete line written to it.
pub(crate) struct Recording<W> {
    pub(crate) inner: W,
    pub(crate) recorder: Arc<Recorder>,
    pub(crate) line: Vec<u8>,
}

impl<W: Write> Write for Recording<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.line.extend_from_slice(&buf[..written]);
        while let Some(end) = self.line.iter().position(|&b| b == b'\n') {
            let rest = self.line.split_off(end + 1);
            let line = std::mem::replace(&mut self.line, rest);
            self.recorder.record(Direction::Out, &String::from_utf8_lossy(&line));
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(path: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn each_line_is_recorded_with_its_way_and_raw_text() {
        let dir = ide_core::testing::scratch("record-format");
        let recorder = Recorder::open(&dir, "a/b").unwrap();
        let mut input = Recording {
            inner: Vec::new(),
            recorder: recorder.clone(),
            line: Vec::new(),
        };
        input.write_all(b"{\"type\":\"user\"}\n{\"type\":").unwrap();
        recorder.record(Direction::In, "{\"type\":\"result\"}\n");
        input.write_all(b"\"control\"}\n").unwrap();
        let recorded = lines(&dir.join("a_b.ndjson"));
        assert_eq!(recorded.len(), 3);
        assert_eq!(recorded[0]["dir"], "out");
        assert_eq!(recorded[0]["frame"], "{\"type\":\"user\"}");
        assert_eq!(recorded[1]["dir"], "in");
        assert_eq!(recorded[1]["frame"], "{\"type\":\"result\"}");
        assert_eq!(recorded[2]["frame"], "{\"type\":\"control\"}");
        assert!(recorded[0]["at"].as_u64().unwrap() > 0);
        assert_eq!(input.inner, b"{\"type\":\"user\"}\n{\"type\":\"control\"}\n");
    }

    #[test]
    fn a_recording_stops_at_its_cap_with_one_marker() {
        let dir = ide_core::testing::scratch("record-cap");
        let recorder = Recorder::open_capped(&dir, "s", 150).unwrap();
        for _ in 0..5 {
            recorder.record(Direction::In, "0123456789");
        }
        let recorded = lines(&dir.join("s.ndjson"));
        assert_eq!(recorded.len(), 3, "{recorded:?}");
        assert_eq!(recorded[2]["capped"], 150);
        assert!(recorded[..2].iter().all(|line| line["frame"] == "0123456789"));
    }

    #[test]
    fn only_old_recordings_are_removed() {
        let dir = ide_core::testing::scratch("record-prune");
        std::fs::write(dir.join("old.ndjson"), "").unwrap();
        std::fs::write(dir.join("other.txt"), "").unwrap();
        let later = SystemTime::now() + Duration::from_secs(3600);
        prune_at(&dir, later, Duration::from_secs(60));
        assert!(!dir.join("old.ndjson").exists());
        assert!(dir.join("other.txt").exists());
        std::fs::write(dir.join("new.ndjson"), "").unwrap();
        prune_at(&dir, SystemTime::now(), Duration::from_secs(60));
        assert!(dir.join("new.ndjson").exists());
    }
}
