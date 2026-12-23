//! What the handle of a session another process runs keeps of its reads, and the changes it still has to ask after.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ide_core::LockRepairing;
use ide_session::{HandleCall, HandleReply};

/// How long a read the handle kept stands before the next read asks the server again.
pub(super) const FRESH: Duration = Duration::from_secs(1);

/// What the handle's reads found last, by the call, and which are being asked again.
#[derive(Default)]
pub(super) struct Kept {
    replies: HashMap<String, (HandleReply, Instant)>,
    asking: HashSet<String>,
    /// The changes whose outcome stayed unclear, by the id they went out under, for the next heartbeat (E424).
    pub(super) unclear: Vec<(String, HandleCall, Instant)>,
}

impl Kept {
    /// The answer kept for `key`, and whether to ask the server again, which is then noted as under way.
    pub(super) fn look(&mut self, key: &str, now: Instant) -> (Option<HandleReply>, bool) {
        let kept = self.replies.get(key);
        let stale = kept.is_none_or(|(_, at)| now.duration_since(*at) >= FRESH);
        let ask = stale && self.asking.insert(key.to_owned());
        (kept.map(|(reply, _)| reply.clone()), ask)
    }

    /// Takes in what the server answered for `key`; whether it differs from what was kept.
    pub(super) fn answered(&mut self, key: &str, reply: Option<HandleReply>, now: Instant) -> bool {
        self.asking.remove(key);
        let Some(reply) = reply else { return false };
        let new = self.replies.get(key).is_none_or(|(kept, _)| *kept != reply);
        self.replies.insert(key.to_owned(), (reply, now));
        new
    }

    /// Takes the changes to ask after again by `now`, letting go of those asked after for as long as `within`, while the
    /// server remembers their ids (F12).
    pub(super) fn take_unclear(&mut self, now: Instant, within: Duration) -> Vec<(String, HandleCall, Instant)> {
        let mut unclear = std::mem::take(&mut self.unclear);
        unclear.retain(|(_, _, since)| now.duration_since(*since) < within);
        unclear
    }

    /// Ages the answers kept of `kept`'s reads, so the next read of each still gets one but asks the server again, as
    /// after the agent said it is ready or its offer changed, which its Remote Control may have done too.
    pub(super) fn forget_reads(kept: &Mutex<Kept>) {
        let Some(old) = Instant::now().checked_sub(FRESH) else {
            return;
        };
        for (_, at) in Kept::lock(kept).replies.values_mut() {
            *at = old;
        }
    }

    /// Whether a change waits for the next heartbeat to ask after it (E424).
    pub(super) fn holds_unclear(kept: &Mutex<Kept>) -> bool {
        !Kept::lock(kept).unclear.is_empty()
    }

    /// After a panic halfway through a change no read is under way any more, so each is asked again.
    fn repair(&mut self) {
        self.asking.clear();
    }

    pub(super) fn lock(kept: &Mutex<Kept>) -> std::sync::MutexGuard<'_, Kept> {
        kept.lock_repairing("the kept reads of a server session's handle", Kept::repair)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_left_unclear_is_asked_after_only_while_the_server_remembers_its_id() {
        let mut kept = Kept::default();
        let (start, within) = (Instant::now(), Duration::from_secs(60));
        kept.unclear.push(("h-1".into(), HandleCall::Release, start));
        assert_eq!(kept.take_unclear(start + within / 2, within).len(), 1);
        assert!(
            kept.unclear.is_empty(),
            "taken to be asked, put back only while still unclear"
        );
        kept.unclear.push(("h-1".into(), HandleCall::Release, start));
        assert!(
            kept.take_unclear(start + within, within).is_empty(),
            "then let go (F12)"
        );
    }

    #[test]
    fn a_read_is_asked_again_once_at_a_time_and_only_when_what_was_kept_is_old() {
        let mut kept = Kept::default();
        let now = Instant::now();
        assert_eq!(kept.look("ready", now), (None, true), "nothing kept: ask");
        assert_eq!(kept.look("ready", now), (None, false), "already asking");
        kept.answered("ready", Some(HandleReply::Flag(true)), now);
        assert_eq!(kept.look("ready", now), (Some(HandleReply::Flag(true)), false));
        let later = now + FRESH;
        assert_eq!(kept.look("ready", later), (Some(HandleReply::Flag(true)), true));
        kept.answered("ready", None, later);
        assert_eq!(
            kept.look("ready", later).0,
            Some(HandleReply::Flag(true)),
            "a failed read keeps the last answer"
        );
        kept.look("usage", later);
        kept.repair();
        assert!(kept.look("usage", later).1, "asked again after the repair");
    }
}
