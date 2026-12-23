//! What goes out to the subscribers: at the end of a flush, or for a call outside of one with the next flush.

use std::sync::Arc;

use ide_thread::{Change, Thread};

use crate::feed::Marked;
use crate::feed::{Batch, Feeds, Signal};
use crate::id::SubscriberId;
use crate::inbox::Inbox;

pub(super) struct Publisher {
    feeds: Feeds,
    /// Changes with every start of the driver.
    generation: u64,
    /// Signals of calls outside a flush.
    held: Vec<Signal>,
    /// Flushes the driver when it is poked.
    inbox: Arc<Inbox>,
}

impl Publisher {
    pub(super) fn new(inbox: Arc<Inbox>) -> Publisher {
        let generation = new_generation();
        Publisher {
            feeds: Feeds::new(generation),
            generation,
            held: Vec::new(),
            inbox,
        }
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    /// Publishes `signals` with the next flush.
    pub(super) fn later(&mut self, signals: Vec<Signal>) {
        if !signals.is_empty() {
            self.held.extend(signals);
            self.inbox.poke();
        }
    }

    /// The signals that waited for this flush.
    pub(super) fn take_held(&mut self) -> Vec<Signal> {
        std::mem::take(&mut self.held)
    }

    pub(super) fn publish(&mut self, changes: &[Change], signals: &[Signal]) -> Vec<SubscriberId> {
        self.feeds.publish(changes, signals)
    }

    pub(super) fn subscribe(&mut self) -> SubscriberId {
        self.feeds.subscribe()
    }

    pub(super) fn subscribe_as(&mut self, key: &str) -> SubscriberId {
        self.feeds.subscribe_as(key)
    }

    /// Ends `subscriber`'s feed; the last one to leave asks for a flush, at which the registry ends the session.
    pub(super) fn unsubscribe(&mut self, subscriber: SubscriberId) -> bool {
        let left = self.feeds.unsubscribe(subscriber);
        if left && self.feeds.len() == 0 {
            self.inbox.poke();
        }
        left
    }

    pub(super) fn subscribers(&self) -> usize {
        self.feeds.len()
    }

    pub(super) fn take(&mut self, subscriber: SubscriberId, thread: &Arc<Thread>) -> Option<Batch> {
        self.feeds.take(subscriber, thread)
    }

    pub(super) fn take_grown(&mut self, subscriber: SubscriberId, whole: bool, thread: &Arc<Thread>) -> Option<Marked> {
        self.feeds.take_grown(subscriber, whole, thread)
    }
}

/// A number that differs for every driver started, also across restarts of the process; in microseconds, as nanoseconds
/// do not fit the whole numbers a JavaScript client reads.
fn new_generation() -> u64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_micros()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generation_is_a_number_every_client_reads_exactly() {
        let generation = new_generation();
        assert!(generation > 1_700_000_000_000_000 && generation < ide_core::json::LARGEST_NUMBER);
    }
}
