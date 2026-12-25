//! The prompts a client hands back to its user as their session ends (X1): the client hears of the end in what it reads
//! of the session, so the server lets one go once that answer is through. Until then, and where the client is gone,
//! it stays kept and unclear, as the client may still come back and hand it over.

use std::time::{Duration, Instant};

use ide_session::TurnId;

use super::Kept;
use super::delivery::{Back, Delivery};

/// How long after an answer went out a sign of life of its client shows that the client has it.
pub(super) const THROUGH: Duration = Duration::from_secs(10);

/// A prompt its client took back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenBack {
    pub key: String,
    /// The session whose thread tells of it.
    pub told: Option<u64>,
    /// The session and turn it waited in.
    pub waited: (u64, TurnId),
}

impl Kept {
    /// Client `client` opened a feed of session `session` under `key`; one that had it open over an earlier connection
    /// is that client again.
    pub fn follows_as(&mut self, key: &str, client: u64, session: u64) {
        let before = self.feeds.insert(key.to_owned(), (client, session));
        let Some((earlier, _)) = before.filter(|(_, followed)| *followed == session) else {
            return;
        };
        for waiting in &mut self.waiting {
            waiting.delivery.came_back(session, earlier, client);
        }
    }

    /// Client `client` lost its connection; whether a prompt it was to take back may be told of now.
    pub fn disconnected(&mut self, client: u64) -> bool {
        let feeds = &self.feeds;
        // Without a feed to open again it never hears of the session.
        let follows = |session| feeds.values().any(|feed| *feed == (client, session));
        let mut released = false;
        for waiting in &mut self.waiting {
            released |= waiting.delivery.disconnected(client, follows);
        }
        released
    }

    /// Client `client` closed its last feed of the ended session `session`; whether a prompt it was to take back may be
    /// told of now.
    pub fn left(&mut self, client: u64, session: u64) -> bool {
        let mut released = false;
        for waiting in &mut self.waiting {
            released |= waiting.delivery.drop_back(session, Some(client));
        }
        released
    }

    /// The answer that tells client `client` of the end of session `session` goes out at `now`.
    pub fn heard_end(&mut self, client: u64, session: u64, now: Instant) {
        for back in self.backs_of(client).filter(|back| back.session == session) {
            back.heard.get_or_insert(now);
        }
    }

    /// The last answer to client `client` did not go out, so it may know of no end.
    pub fn went_unheard(&mut self, client: u64) {
        for back in self.backs_of(client) {
            back.heard = None;
        }
    }

    /// What client `client` is to take back.
    fn backs_of(&mut self, client: u64) -> impl Iterator<Item = &mut Back> {
        (self.waiting.iter_mut()).filter_map(move |waiting| waiting.delivery.back_of(client))
    }

    /// Lets go of the prompts client `client` handed back, as a later call on their session `session` shows, or where
    /// it names none, a sign of life well after the answer, at `now`.
    pub fn taken_back(&mut self, client: u64, session: Option<u64>, now: Instant) -> Vec<TakenBack> {
        let through = |back: &Back| {
            let through = back.heard.is_some_and(|heard| match session {
                Some(session) => back.session == session,
                None => now.saturating_duration_since(heard) >= THROUGH,
            });
            through && back.asker.client == client
        };
        let taken = (self.waiting.iter())
            .filter_map(|waiting| match &waiting.delivery {
                Delivery::Unclear { back: Some(back), told } if through(back) => Some(TakenBack {
                    key: waiting.head.key.clone(),
                    told: *told,
                    waited: (back.session, back.turn),
                }),
                Delivery::Queued { .. } | Delivery::Resting { .. } | Delivery::Unclear { .. } => None,
            })
            .collect();
        self.let_go(|waiting| waiting.delivery.back().is_some_and(through));
        taken
    }

    /// Whether the answer to client `client`, which asks at `now` for a turn of a session by `waited`, gives it back the
    /// prompt of its own that waited there as the session ended; the prompt stays kept until the client has the answer.
    pub fn asked_back(&mut self, client: u64, waited: (u64, TurnId), now: Instant) -> bool {
        let back = (self.backs_of(client)).find(|back| (back.session, back.turn) == waited);
        if let Some(back) = back {
            back.heard.get_or_insert(now);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests;
