//! What a client in another process reads of a session at once (E462): the batches of its feeds, the flags and, where
//! they changed, the offer and the settings, all as of one moment in the driver.

use ide_core::json::{As, List, named_fields};
use ide_core::unknown::readable_or_default;
use ide_thread::Capabilities;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::{Driver, Marked, Offer, PathKind, SubscriberId};

/// The flags of a session a view reads together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionState {
    pub kind: PathKind,
    /// Whether it has ended or is being stopped.
    pub ended: bool,
    /// Whether its agent has opened the conversation.
    #[serde(default)]
    pub ready: bool,
    pub takes_prompts: bool,
    /// Whether a recording plays instead of an agent.
    pub replay: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedAsk {
    #[serde(rename = "feed")]
    pub subscriber: SubscriberId,
    /// Whether its copy missed a batch and takes the whole thread.
    #[serde(default)]
    pub whole: bool,
    /// The generation of the feeds `subscriber` was given in, as a later driver of the session numbers its own anew.
    pub generation: u64,
}

/// What the agent of a session offers and its modes and settings, as [`Command::Offer`](crate::Command::Offer) and
/// [`Command::Settings`](crate::Command::Settings) answer them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Offered {
    #[serde(default, deserialize_with = "readable_or_default")]
    pub offer: Option<Offer>,
    #[serde(default, deserialize_with = "readable_or_default")]
    pub settings: Option<Capabilities>,
}

named_fields! {
    /// What waited in the feed of a subscriber.
    Waited { feed: SubscriberId, batch: Option<Marked> }
}

named_fields! {
    /// [`Waited`] with its batch not yet read.
    CameFor { feed: SubscriberId, batch: Option<Box<RawValue>> }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "Came")]
pub struct FeedsRead {
    /// What waited in each feed asked for; `None` for a subscriber the driver does not know, or knows of another
    /// generation.
    #[serde(with = "As::<List<Waited>>")]
    pub feeds: Vec<(SubscriberId, Option<Marked>)>,
    pub state: SessionState,
    /// Present where one of the batches may tell of a change.
    pub offered: Option<Offered>,
    /// The feeds whose batch a newer driver sent in a way this version cannot read: they missed it and take the whole
    /// thread next.
    #[serde(skip)]
    pub unread: Vec<SubscriberId>,
}

/// [`FeedsRead`] before its batches are read, each on its own.
#[derive(Deserialize)]
struct Came {
    #[serde(with = "As::<List<CameFor>>")]
    feeds: Vec<(SubscriberId, Option<Box<RawValue>>)>,
    state: SessionState,
    offered: Option<Offered>,
}

impl From<Came> for FeedsRead {
    fn from(came: Came) -> FeedsRead {
        let mut read = FeedsRead {
            feeds: Vec::with_capacity(came.feeds.len()),
            state: came.state,
            offered: came.offered,
            unread: Vec::new(),
        };
        for (subscriber, batch) in came.feeds {
            match batch.map(|batch| serde_json::from_str(batch.get())).transpose() {
                Ok(batch) => read.feeds.push((subscriber, batch)),
                Err(error) => {
                    // serde's error may quote the conversation, so only its kind and place are told.
                    let (kind, at) = (error.classify(), error.column());
                    ide_core::diag::report("reading a session's changes", format!("{kind:?} error at byte {at}"));
                    read.unread.push(subscriber);
                }
            }
        }
        read
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenedFeed {
    #[serde(rename = "feed")]
    pub subscriber: SubscriberId,
    /// The whole thread with the control events that wait.
    pub first: Marked,
    pub state: SessionState,
    pub offered: Offered,
}

impl Driver {
    pub(crate) fn read(&mut self, asks: &[FeedAsk]) -> FeedsRead {
        let feeds: Vec<_> = (asks.iter())
            .map(|ask| {
                let ours = ask.generation == self.generation();
                let taken = ours.then(|| self.take_grown(ask.subscriber, ask.whole)).flatten();
                (ask.subscriber, taken)
            })
            .collect();
        let anew = asks.iter().any(|ask| ask.whole)
            || (feeds.iter()).any(|(_, taken)| taken.as_ref().is_some_and(Marked::tells_offer));
        FeedsRead {
            feeds,
            state: self.state(),
            offered: anew.then(|| offered(self)),
            unread: Vec::new(),
        }
    }

    /// The feed under `key` with its first batch; `None` once the session has ended.
    pub(crate) fn open_feed(&mut self, key: &str) -> Option<OpenedFeed> {
        if self.is_stopping() {
            return None;
        }
        let subscriber = self.subscribe_as(key);
        Some(OpenedFeed {
            subscriber,
            first: self.take_grown(subscriber, true)?,
            state: self.state(),
            offered: offered(self),
        })
    }
}

fn offered(driver: &Driver) -> Offered {
    Offered {
        offer: driver.offer(),
        settings: driver.settings(),
    }
}

#[cfg(test)]
mod tests;
