//! The user's CI host rules on the server's machine, for the factory and the iPhone's CI view: as a Mac client sent them
//! last (E294), kept for while none is connected.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use ide_ci::{CI_HOSTS, HostRule};
use ide_core::{LockRepairing, atomic_write};
use serde::{Deserialize, Serialize};

/// What a client sent last, and the file that keeps it.
#[derive(Default)]
pub(crate) struct CiHosts {
    file: OnceLock<PathBuf>,
    sent: Mutex<Option<Sent>>,
}

/// The entries of the rules at the revision of the client's settings.
#[derive(Serialize, Deserialize)]
struct Sent {
    revision: u64,
    entries: Vec<String>,
}

impl CiHosts {
    /// Keeps the rules in `file` from now on, starting with what it holds.
    pub(crate) fn keep_in(&self, file: PathBuf) {
        let _ = self.file.set(file);
        *self.sent() = self.kept();
    }

    /// The rules the file holds.
    fn kept(&self) -> Option<Sent> {
        atomic_write::read_json(self.file.get()?).unwrap_or_else(|why| {
            ide_core::diag::report("reading the CI host rules", why);
            None
        })
    }

    fn sent(&self) -> MutexGuard<'_, Option<Sent>> {
        self.sent
            .lock_repairing("the CI host rules", |sent| *sent = self.kept())
    }

    /// Takes `entries` as the user's rules at `revision`, unless newer ones are known.
    pub(crate) fn take(&self, revision: u64, entries: Vec<String>) {
        let mut sent = self.sent();
        if sent.as_ref().is_some_and(|known| known.revision >= revision) {
            return;
        }
        let taken = sent.insert(Sent { revision, entries });
        if let Some(file) = self.file.get()
            && let Err(why) = atomic_write::write_json(file, taken)
        {
            ide_core::diag::report("keeping the CI host rules", why);
        }
    }

    /// The rules a client sent last; before the first, those of this machine's own settings.
    pub(crate) fn rules(&self) -> Vec<HostRule> {
        match &*self.sent() {
            Some(sent) => HostRule::read(&sent.entries),
            None => HostRule::read(&ide_core::settings::Settings::load_user().get(&CI_HOSTS)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(hosts: &CiHosts) -> Vec<String> {
        hosts.rules().iter().map(HostRule::entry).collect()
    }

    #[test]
    fn the_newest_rules_a_client_sent_hold_also_after_a_restart() {
        let dir = ide_core::testing::Scratch::new("server-ci-hosts");
        let file = dir.path().join("server-ci-hosts.json");
        let hosts = CiHosts::default();
        hosts.keep_in(file.clone());
        hosts.take(5, vec!["forgejo=forgejo@code.example.com".into()]);
        hosts.take(4, vec!["old=gitea".into()]);
        assert_eq!(entries(&hosts), ["forgejo=forgejo@code.example.com"]);
        let again = CiHosts::default();
        again.keep_in(file);
        assert_eq!(entries(&again), ["forgejo=forgejo@code.example.com"]);
    }
}
