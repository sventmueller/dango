//! What the server keeps for the iPhone, whichever way it comes: who the server is to it, and what both ways know of its
//! commands and of what they showed it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_companion::Device;
use ide_core::LockIgnoringPoison;

use super::ids::{self, Ids};
use super::outcome::Handled;
use super::run_once::Once;
use super::slow_cache::Fresh;

mod names;
mod opened;
mod prompted;
mod revisions;
mod saved;

use names::Names;
use opened::Opened;
pub use prompted::Prompted;
use revisions::Revisions;

pub(crate) use revisions::FIT_BYTES;
pub(crate) use saved::Saved;

/// Who the server is to the iPhone: the prefix of its ids, its name and its kind of machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub prefix: String,
    pub name: String,
    pub device: Device,
}

impl Identity {
    /// The identity of a server whose app did not give one: from the machine's id on Linux.
    pub fn here() -> Identity {
        Identity {
            prefix: ids::prefix(),
            name: ids::host_name(),
            device: if cfg!(target_os = "linux") {
                Device::Linux
            } else {
                Device::Mac
            },
        }
    }

    pub fn ids(&self) -> Ids {
        Ids {
            prefix: self.prefix.clone(),
        }
    }
}

/// What wakes the iCloud bridge before its next round.
pub enum Wake {
    Changed,
    /// A Mac client answered command `command`.
    Answered {
        command: String,
        handled: Box<Handled>,
    },
}

/// What the hub keeps of the iPhone's bridge.
pub struct Companion {
    identity: Mutex<Option<Identity>>,
    bridging: AtomicBool,
    wake: Mutex<Option<Sender<Wake>>>,
    /// Whether a [`Wake::Changed`] waits for the bridge, so changes that come faster than its rounds queue one wake.
    change_waits: AtomicBool,
    /// The Git lines of workspaces no client reports, read again once they are a while old.
    git: Fresh<ide_companion::GitSummary>,
    /// The CI lines of trusted workspaces no client reports, asked of the service again once a minute.
    ci: Fresh<ide_companion::CiSummary>,
    /// The renewed CI tokens the keychain did not take, which the factory's services share.
    unsaved: ide_ci::Unsaved,
    /// The agents installed on this machine, searched for on the `PATH` again once a minute.
    agents: Fresh<Vec<ide_companion::AgentOffer>>,
    /// The threads of Claude tabs whose session the server does not run yet.
    saved: Saved,
    /// The id each thread was first shown by.
    names: Names,
    /// The commands taken by either way.
    once: Arc<Once>,
    /// The sessions the iPhone's commands opened.
    opened: Opened,
    /// The revision of each thread either way gives.
    revisions: Revisions,
    /// The lines the iPhone's prompts became.
    prompted: Prompted,
}

impl Default for Companion {
    fn default() -> Self {
        Companion {
            identity: Mutex::default(),
            bridging: AtomicBool::default(),
            wake: Mutex::default(),
            change_waits: AtomicBool::default(),
            git: Fresh::default(),
            ci: Fresh::new(Duration::from_secs(60)),
            unsaved: ide_ci::Unsaved::default(),
            agents: Fresh::new(crate::catalogue::KEPT),
            saved: Saved::default(),
            names: Names::default(),
            once: Arc::default(),
            opened: Opened::default(),
            revisions: Revisions::default(),
            prompted: Prompted::default(),
        }
    }
}

impl Companion {
    pub(crate) fn agents(&self) -> &Fresh<Vec<ide_companion::AgentOffer>> {
        &self.agents
    }

    /// The CI lines of trusted workspaces no client reports.
    pub(crate) fn ci(&self) -> &Fresh<ide_companion::CiSummary> {
        &self.ci
    }

    /// The renewed CI tokens the keychain did not take.
    pub fn unsaved_tokens(&self) -> &ide_ci::Unsaved {
        &self.unsaved
    }

    /// The threads of Claude tabs whose session the server does not run yet.
    pub(crate) fn saved(&self) -> &Saved {
        &self.saved
    }

    /// The id each thread was first shown by.
    pub(crate) fn names(&self) -> &Names {
        &self.names
    }

    /// The commands taken by either way.
    pub fn once(&self) -> &Arc<Once> {
        &self.once
    }

    /// The sessions the iPhone's commands opened.
    pub(crate) fn opened(&self) -> &Opened {
        &self.opened
    }

    /// The revision of each thread either way gives.
    pub(crate) fn revisions(&self) -> &Revisions {
        &self.revisions
    }

    /// The lines the iPhone's prompts became.
    pub fn prompted(&self) -> &Prompted {
        &self.prompted
    }

    /// The Git lines of workspaces no client reports.
    pub(crate) fn git(&self) -> &Fresh<ide_companion::GitSummary> {
        &self.git
    }

    pub fn identity(&self) -> Identity {
        self.identity
            .lock_ignoring_poison()
            .get_or_insert_with(Identity::here)
            .clone()
    }

    pub fn set_identity(&self, identity: Identity) {
        *self.identity.lock_ignoring_poison() = Some(identity);
    }

    /// Whether the iCloud bridge writes for the iPhone, so the app does not.
    pub fn bridging(&self) -> bool {
        self.bridging.load(Ordering::Relaxed)
    }

    /// Sets whether the bridge writes, and says whether that changed.
    pub(crate) fn set_bridging(&self, on: bool) -> bool {
        self.bridging.swap(on, Ordering::Relaxed) != on
    }

    /// The channel the iCloud bridge listens to, made once for the bridge that starts. It needs no bound: changes queue a
    /// single wake until the bridge heard it ([`Companion::change_heard`]), and answers come one per command handed on.
    pub fn channel(&self) -> (Sender<Wake>, mpsc::Receiver<Wake>) {
        let (sender, receiver) = mpsc::channel();
        let mut wake = self.wake.lock_ignoring_poison();
        *wake = Some(sender.clone());
        self.change_waits.store(false, Ordering::Release);
        (sender, receiver)
    }

    /// Lets the iCloud bridge write the change soon; a change while one waits joins it, as the bridge's round reads
    /// everything as it is then.
    pub fn changed(&self) {
        let wake = self.wake.lock_ignoring_poison();
        if self.change_waits.swap(true, Ordering::AcqRel) {
            return;
        }
        let sent = wake.as_ref().is_some_and(|wake| wake.send(Wake::Changed).is_ok());
        if !sent {
            self.change_waits.store(false, Ordering::Release);
        }
    }

    /// The bridge took the wake of a change and reads everything after this; the next change wakes it again.
    pub(crate) fn change_heard(&self) {
        self.change_waits.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_faster_than_the_bridge_queue_one_wake_until_it_heard_it() {
        let companion = Companion::default();
        let (_, wakes) = companion.channel();
        for _ in 0..1000 {
            companion.changed();
        }
        assert!(matches!(wakes.try_recv(), Ok(Wake::Changed)));
        assert!(wakes.try_recv().is_err(), "a thousand changes, one wake");
        companion.change_heard();
        companion.changed();
        assert!(
            matches!(wakes.try_recv(), Ok(Wake::Changed)),
            "a change after the bridge heard wakes it again"
        );
    }

    #[test]
    fn a_change_before_the_bridge_started_does_not_keep_its_first_wake_back() {
        let companion = Companion::default();
        companion.changed();
        let (_, wakes) = companion.channel();
        companion.changed();
        assert!(matches!(wakes.try_recv(), Ok(Wake::Changed)));
        let (_, later) = companion.channel();
        companion.changed();
        assert!(
            matches!(later.try_recv(), Ok(Wake::Changed)),
            "a bridge started again hears the next change"
        );
    }
}
