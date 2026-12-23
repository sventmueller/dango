//! What keeps a token's renewal safe where the service replaces the refresh token each time, as GitLab does: one
//! renewal per host at a time in every process that shares the keychain, and the new token kept in memory until the
//! keychain took it.

use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;

use crate::kept::Kept;

/// How often a wait for the lock looks again.
const POLL: Duration = Duration::from_millis(50);

/// Takes the lock for renewing the token of `host` in the folder `dir`, waiting at most `wait`; it holds against other
/// threads as well as other processes until the file is dropped.
pub(crate) fn lock(dir: &Path, host: &str, wait: Duration) -> io::Result<File> {
    std::fs::create_dir_all(dir)?;
    let name: String = host
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '-' })
        .collect();
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(dir.join(format!("{name}.lock")))?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(POLL),
            Err(TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "another renewal takes too long",
                ));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

/// The renewed tokens the keychain did not take, which every [`Auth`](crate::Auth) of a process shares: the refresh
/// token they replaced is dead, so losing one would sign the user out.
#[derive(Clone, Default)]
pub struct Unsaved(Arc<Mutex<HashMap<String, Held>>>);

/// A renewed token that is only in memory.
#[derive(Clone)]
pub(crate) struct Held {
    pub(crate) account: String,
    pub(crate) kept: Kept,
    /// The refresh tokens it and those before it replaced.
    spent: Vec<String>,
}

impl Unsaved {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<String, Held>> {
        self.0.lock_ignoring_poison()
    }

    /// Holds `kept` of `account` on `host`, which replaced the refresh token `spent`.
    pub(crate) fn hold(&self, host: &str, account: &str, kept: Kept, spent: String) {
        let mut all = self.all();
        let mut earlier = all
            .remove(host)
            .filter(|held| held.account == account)
            .map_or_else(Vec::new, |held| held.spent);
        earlier.push(spent);
        let held = Held {
            account: account.to_string(),
            kept,
            spent: earlier,
        };
        all.insert(host.to_string(), held);
    }

    /// What replaces `stored`, which the keychain has for `account` on `host`; anything but a token already replaced is
    /// newer than what is held, as after signing in again, and lets go of it.
    pub(crate) fn in_place_of(&self, host: &str, account: &str, stored: &Kept) -> Option<Kept> {
        let mut all = self.all();
        let held = all.get(host)?;
        let replaced = held.account == account && stored.refresh.as_ref().is_some_and(|old| held.spent.contains(old));
        if replaced {
            return Some(held.kept.clone());
        }
        all.remove(host);
        None
    }

    pub(crate) fn held(&self, host: &str) -> Option<Held> {
        self.all().get(host).cloned()
    }

    pub(crate) fn let_go(&self, host: &str) {
        self.all().remove(host);
    }
}

impl std::fmt::Debug for Unsaved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hosts: Vec<String> = self.all().keys().cloned().collect();
        f.debug_tuple("Unsaved").field(&hosts).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_holds_against_another_opening_of_its_file_until_it_is_dropped() {
        let dir = ide_core::testing::scratch("ci-lock");
        let held = lock(&dir, "ci:gitlab:gitlab.com", Duration::ZERO).unwrap();
        let refused = lock(&dir, "ci:gitlab:gitlab.com", Duration::from_millis(60)).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::TimedOut);
        assert!(lock(&dir, "ci:gitlab:other.example", Duration::ZERO).is_ok());
        drop(held);
        assert!(lock(&dir, "ci:gitlab:gitlab.com", Duration::ZERO).is_ok());
    }
}
