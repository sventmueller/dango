//! What the server keeps for the iPhone, whichever way it comes: who the server is to it, and what both ways know of its
//! commands and of what they showed it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_companion::Device;
use ide_core::LockIgnoringPoison;

use super::commands::Handled;
use super::ids::{self, Ids};
use super::names::Names;
use super::opened_by::Opened;
use super::prompt_lines::Prompted;
use super::revisions::Revisions;
use super::run_once::Once;
use super::saved::Saved;
use super::slow_cache::Fresh;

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

    pub(crate) fn ids(&self) -> Ids {
        Ids {
            prefix: self.prefix.clone(),
        }
    }
}

/// What wakes the iCloud bridge before its next round.
pub(crate) enum Wake {
    /// The workspaces changed.
    Changed,
    /// A Mac client answered command `command`.
    Answered { command: String, handled: Box<Handled> },
}

/// What the hub keeps of the iPhone's bridge.
pub(crate) struct Companion {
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
    /// The id each thread was first shown by (E404).
    names: Names,
    /// The commands taken by either way (E410).
    once: Arc<Once>,
    /// The sessions the iPhone's commands opened (E417).
    opened: Opened,
    /// The revision of each thread either way gives (E419).
    revisions: Revisions,
    /// The lines the iPhone's prompts became (E409, E412).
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
    /// The agents installed on this machine.
    pub(crate) fn agents(&self) -> &Fresh<Vec<ide_companion::AgentOffer>> {
        &self.agents
    }

    /// The CI lines of trusted workspaces no client reports.
    pub(crate) fn ci(&self) -> &Fresh<ide_companion::CiSummary> {
        &self.ci
    }

    /// The renewed CI tokens the keychain did not take.
    pub(crate) fn unsaved_tokens(&self) -> &ide_ci::Unsaved {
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
    pub(crate) fn once(&self) -> &Arc<Once> {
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
    pub(crate) fn prompted(&self) -> &Prompted {
        &self.prompted
    }

    /// The Git lines of workspaces no client reports.
    pub(crate) fn git(&self) -> &Fresh<ide_companion::GitSummary> {
        &self.git
    }

    pub(crate) fn identity(&self) -> Identity {
        self.identity
            .lock_ignoring_poison()
            .get_or_insert_with(Identity::here)
            .clone()
    }

    pub(crate) fn set_identity(&self, identity: Identity) {
        *self.identity.lock_ignoring_poison() = Some(identity);
    }

    /// Whether the iCloud bridge writes for the iPhone, so the app does not.
    pub(crate) fn bridging(&self) -> bool {
        self.bridging.load(Ordering::Relaxed)
    }

    /// Sets whether the bridge writes, and says whether that changed.
    pub(crate) fn set_bridging(&self, on: bool) -> bool {
        self.bridging.swap(on, Ordering::Relaxed) != on
    }

    /// The channel the iCloud bridge listens to, made once for the bridge that starts. It needs no bound: changes queue a
    /// single wake until the bridge heard it ([`Companion::change_heard`]), and answers come one per command handed on.
    pub(crate) fn channel(&self) -> (Sender<Wake>, mpsc::Receiver<Wake>) {
        let (sender, receiver) = mpsc::channel();
        let mut wake = self.wake.lock_ignoring_poison();
        *wake = Some(sender.clone());
        self.change_waits.store(false, Ordering::Release);
        (sender, receiver)
    }

    /// Lets the iCloud bridge write the change soon; a change while one waits joins it, as the bridge's round reads
    /// everything as it is then.
    pub(crate) fn changed(&self) {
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
