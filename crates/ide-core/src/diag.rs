//! What goes wrong out of the user's sight in a crate without a window — a frame that does not decode, a message of a
//! known type that fails to parse, an error nobody waits for — reported through one hook the app installs. Each kind
//! of report is limited to a few per minute, so a server that sends garbage in a loop cannot flood the system log.

use std::collections::HashMap;
use std::fmt::Display;
use std::io;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::poison::LockIgnoringPoison;

/// Where reports go: what failed, then the detail.
pub(crate) type Hook = Box<dyn Fn(&str, &str) + Send + Sync>;

/// How many reports of one kind pass per window.
pub(crate) const BURST: u32 = 5;

/// The window over which [`BURST`] is counted.
pub(crate) const WINDOW: Duration = Duration::from_secs(60);

static HOOK: OnceLock<Hook> = OnceLock::new();
static SEEN: OnceLock<Mutex<HashMap<String, Count>>> = OnceLock::new();

struct Count {
    since: Instant,
    passed: u32,
    held_back: u32,
}

/// Sends every later report to `hook`; the first installation wins. Until then reports go to standard error.
pub fn install(hook: Hook) {
    let _ = HOOK.set(hook);
}

/// Reports that `what` failed with `detail`, unless reports of `what` already used up this window.
pub fn report(what: &str, detail: impl Display) {
    let Some(held_back) = admit(what, Instant::now()) else {
        return;
    };
    let detail = if held_back == 0 {
        detail.to_string()
    } else {
        format!("{detail} ({held_back} more like it held back)")
    };
    match HOOK.get() {
        Some(hook) => hook(what, &detail),
        None => eprintln!("{what}: {detail}"),
    }
}

/// What `result` gave, or `None` where nothing is at `path`; any other failure is reported as `what` with the path.
pub fn unless_missing<T>(what: &str, path: &Path, result: io::Result<T>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            if let Some(detail) = unexpected(path, &error) {
                report(what, detail);
            }
            None
        }
    }
}

/// What a report says of `error` at `path`, unless it only means that nothing is there.
fn unexpected(path: &Path, error: &io::Error) -> Option<String> {
    (error.kind() != io::ErrorKind::NotFound).then(|| format!("{}: {error}", path.display()))
}

/// `Some(held back since the last report)` when a report of `what` may pass at `now`.
fn admit(what: &str, now: Instant) -> Option<u32> {
    let mut seen = SEEN.get_or_init(Mutex::default).lock_ignoring_poison();
    let count = seen.entry(what.to_owned()).or_insert(Count {
        since: now,
        passed: 0,
        held_back: 0,
    });
    if now.duration_since(count.since) >= WINDOW {
        count.since = now;
        count.passed = 0;
    }
    if count.passed >= BURST {
        count.held_back += 1;
        return None;
    }
    count.passed += 1;
    Some(std::mem::take(&mut count.held_back))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_passes_then_the_rest_waits_for_the_next_window() {
        let start = Instant::now();
        let what = "diag test burst";
        for _ in 0..BURST {
            assert_eq!(admit(what, start), Some(0));
        }
        assert_eq!(admit(what, start), None);
        assert_eq!(admit(what, start + Duration::from_secs(1)), None);
        assert_eq!(admit(what, start + WINDOW), Some(2));
        assert_eq!(admit(what, start + WINDOW), Some(0));
    }

    #[test]
    fn kinds_are_counted_apart() {
        let now = Instant::now();
        for _ in 0..BURST {
            assert!(admit("diag test one", now).is_some());
        }
        assert!(admit("diag test one", now).is_none());
        assert!(admit("diag test two", now).is_some());
    }

    #[test]
    fn only_a_failure_other_than_a_missing_file_is_worth_a_report() {
        let dir = crate::testing::scratch("diag-unless-missing");
        let file = dir.join("file");
        std::fs::write(&file, "secret").unwrap();
        let read = |path: &Path| unless_missing("diag test unless missing", path, std::fs::read_to_string(path));
        assert_eq!(read(&file).as_deref(), Some("secret"));
        assert_eq!(read(&dir.join("gone")), None);
        assert_eq!(read(&dir), None);

        let gone = std::fs::read(dir.join("gone")).unwrap_err();
        assert_eq!(unexpected(&dir.join("gone"), &gone), None);
        let folder = std::fs::read(&*dir).unwrap_err();
        let said = unexpected(&dir, &folder).unwrap();
        assert!(said.starts_with(&dir.display().to_string()), "{said}");
    }
}
