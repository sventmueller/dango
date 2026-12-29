//! What a server keeps of the ones it is connected with, which `linked` works with: the keys, what they showed last and
//! who follows them. Who they are and what they may do is in the network's directory.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use ide_core::{IgnoringPoison, LockRepairing};
use ide_peering::rights;
use ide_peering::sent::Sent;
use ide_peering::taken::Taken;
use ide_peering::wire::{CentralClaim, CentralMark, Contact, MoveStep, Moved, Right, SharedState};
use ide_secrets::SecretStore;
use ide_wire::Refusal;
use ide_wire_net::KeyPair;

use crate::Client;

/// An invitation this server gave, until another server connects with it.
pub(crate) struct Invited {
    pub(crate) pair: KeyPair,
    pub(crate) until: Instant,
}

/// How another server stands, and what it showed last.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Seen {
    pub(crate) contact: Contact,
    pub(crate) state: Option<SharedState>,
}

/// The central workspace of this server as its connections to the others know it, which lie below it.
pub(crate) trait CentralSide: Send + Sync {
    /// The one here as the others see it.
    fn mark(&self) -> Option<CentralMark>;
    /// Takes what the server `from` claims and says what this one does.
    fn heard(&self, from: &str, claim: CentralClaim) -> CentralClaim;
    /// Answers a step of the move `id`.
    fn asked(&self, from: &str, id: &str, step: MoveStep) -> Result<Moved, Refusal>;
    /// Tells and asks `server` over `client`.
    fn look(&self, server: &str, client: &Client);
    /// `server` is not connected any more; says why that could not be noted.
    fn part(&self, server: &str) -> Result<(), Refusal>;
}

/// The other servers as this one keeps them; without a store for the keys it knows none.
#[derive(Default)]
pub(crate) struct Links {
    /// None where this server can have no central workspace.
    pub(crate) central: OnceLock<Box<dyn CentralSide>>,
    pub(crate) secrets: OnceLock<Arc<dyn SecretStore>>,
    pub(crate) file: OnceLock<PathBuf>,
    pub(crate) invited: Mutex<Vec<Invited>>,
    /// By the id of the server.
    seen: Mutex<BTreeMap<String, Seen>>,
    /// Told of each change of `seen` that a server brought.
    seen_anew: Condvar,
    /// The servers with a thread that follows them.
    pub(crate) followed: Mutex<HashSet<String>>,
    /// Held while the state is put together for another server, so many asks cost no more than one at a time.
    pub(crate) gathering: Mutex<()>,
    /// What the others gave this one to do.
    pub(crate) taken: OnceLock<Mutex<Taken>>,
    /// What this one gave the others to do.
    pub(crate) sent: OnceLock<Mutex<Sent>>,
    /// The work of others that waits for the user's answer or is about to begin, by the server and its id.
    busy: Mutex<HashSet<Key>>,
    /// The keys of the texts for threads that an earlier run of the server kept and that this one sends itself.
    waiting: Mutex<HashSet<String>>,
    /// Told whenever a piece of work is let go of.
    settled: Condvar,
    /// What another server can be allowed here.
    pub(crate) grantable: OnceLock<Vec<Right>>,
    news: Mutex<u64>,
    told: Condvar,
}

/// A piece of work by the server that gave it and that server's id of it.
pub(crate) type Key = (String, String);

/// What the keys begin with under which the agents' prompts of such work are kept.
const PROMPTS: &str = "servers:";

/// The key of the tab and the prompt of the work `key`.
pub(crate) fn once((server, id): &Key) -> String {
    format!("{PROMPTS}{server}:{id}")
}

/// Held by the one thread that has a piece of work in hand.
pub(crate) struct InHand {
    links: Arc<Links>,
    key: Key,
}

impl Drop for InHand {
    fn drop(&mut self) {
        self.links.busy().remove(&self.key);
        self.links.settled.notify_all();
    }
}

impl Links {
    pub(crate) fn central(&self) -> Option<&dyn CentralSide> {
        self.central.get().map(|side| &**side)
    }

    pub(crate) fn are_kept(&self) -> bool {
        self.secrets.get().is_some()
    }

    pub(crate) fn grantable(&self) -> &[Right] {
        (self.grantable).get_or_init(|| rights::grantable(cfg!(target_os = "macos"), rights::SHIPS_UNWATCHED_WORK))
    }

    /// What was taken from others; none without a store for the keys.
    pub(crate) fn taken(&self) -> Option<MutexGuard<'_, Taken>> {
        // Each change is on the disk before it is in memory, so one that broke off left nothing half done.
        Some(self.taken.get()?.lock_repairing("the work of other servers", |_| {}))
    }

    /// Notes that the thread `to` goes on with what `from` did, so it stays the work of another server where that was.
    pub(crate) fn pass(&self, from: &str, to: &str) {
        let Some(mut taken) = self.taken() else { return };
        let Some(server) = taken.origin(from).map(str::to_owned) else {
            return;
        };
        if let Err(error) = taken.note_thread(to, &server) {
            ide_core::diag::report("keeping which server a thread works for", error);
        }
    }

    pub(crate) fn sent(&self) -> Option<MutexGuard<'_, Sent>> {
        Some(
            self.sent
                .get()?
                .lock_repairing("the work given to other servers", |_| {}),
        )
    }

    fn busy(&self) -> MutexGuard<'_, HashSet<Key>> {
        self.busy.lock_repairing("the work of other servers in hand", |_| {})
    }

    /// Takes the work `key` in hand, unless another thread has it.
    pub(crate) fn take_in_hand(self: &Arc<Self>, key: &Key) -> Option<InHand> {
        self.busy().insert(key.clone()).then(|| InHand {
            links: Arc::clone(self),
            key: key.clone(),
        })
    }

    fn waiting(&self) -> MutexGuard<'_, HashSet<String>> {
        self.waiting.lock_repairing("the kept texts of other servers", |_| {})
    }

    /// The server found the prompt of the call `once` on its disk as it started and sends it.
    pub(crate) fn note_waiting(&self, once: &str) {
        if once.starts_with(PROMPTS) {
            self.waiting().insert(once.to_owned());
        }
    }

    pub(crate) fn sends_already(&self, key: &Key) -> bool {
        self.waiting().contains(&once(key))
    }

    pub(crate) fn is_in_hand(&self, key: &Key) -> bool {
        self.busy().contains(key)
    }

    /// Waits up to `limit` until nobody has `key` in hand any more, for tests; whether that is so.
    #[cfg(test)]
    pub(crate) fn wait_settled(&self, key: &Key, limit: Duration) -> bool {
        let waited = (self.settled).wait_timeout_while(self.busy(), limit, |busy| busy.contains(key));
        let (busy, _) = waited.ignoring_poison();
        !busy.contains(key)
    }

    pub(crate) fn invited(&self) -> MutexGuard<'_, Vec<Invited>> {
        self.invited.lock_repairing("the invitations of servers", |_| {})
    }

    pub(crate) fn seen(&self) -> MutexGuard<'_, BTreeMap<String, Seen>> {
        self.seen.lock_repairing("what other servers showed", |_| {})
    }

    /// Changes what is kept of the servers by what one of them brought.
    pub(crate) fn see(&self, change: impl FnOnce(&mut BTreeMap<String, Seen>)) {
        change(&mut self.seen());
        self.seen_anew.notify_all();
    }

    /// Waits up to `limit` until `server` stands as `wanted` says, for tests; whether it does.
    #[cfg(test)]
    pub(crate) fn wait_for(&self, server: &str, limit: Duration, wanted: impl Fn(&Seen) -> bool) -> bool {
        let is_so = |seen: &BTreeMap<String, Seen>| seen.get(server).is_some_and(&wanted);
        let waited = (self.seen_anew).wait_timeout_while(self.seen(), limit, |seen| !is_so(seen));
        let (seen, _) = waited.ignoring_poison();
        is_so(&seen)
    }

    pub(crate) fn followed(&self) -> MutexGuard<'_, HashSet<String>> {
        self.followed.lock_repairing("the servers followed", |_| {})
    }

    /// Has every follower look at once, as after a change of the list.
    pub(crate) fn wake(&self) {
        *self.news() += 1;
        self.told.notify_all();
    }

    fn news(&self) -> MutexGuard<'_, u64> {
        self.news.lock_repairing("the news of other servers", |_| {})
    }

    pub(crate) fn now(&self) -> u64 {
        *self.news()
    }

    /// Waits for `pause`, or until news after `heard`; whether there were some.
    pub(crate) fn rest(&self, pause: Duration, heard: u64) -> bool {
        let news = self.news();
        let (news, _) = (self.told.wait_timeout_while(news, pause, |news| *news == heard)).ignoring_poison();
        *news != heard
    }
}
