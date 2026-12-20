//! The prompts a client hands back to its user as their session ends (X1): the client hears of the end in what it reads
//! of the session, so the server lets one go once that answer is through. Until then, and where the client is gone,
//! it stays kept and unclear, as the client may still come back and hand it over.

use std::time::{Duration, Instant};

use ide_session::TurnId;

use super::{Asker, Kept, Waiting};

/// How long after an answer went out a sign of life of its client shows that the client has it.
pub(crate) const THROUGH: Duration = Duration::from_secs(10);

/// A prompt its client took back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TakenBack {
    pub(crate) key: String,
    /// The session whose thread tells of it.
    pub(crate) told: Option<u64>,
    /// The session and turn it waited in.
    pub(crate) waited: (u64, TurnId),
}

impl Kept {
    /// Client `client` opened a feed of session `session` under `key`; one that had it open over an earlier connection
    /// is that client again.
    pub(crate) fn follows_as(&mut self, key: &str, client: u64, session: u64) {
        let before = self.feeds.insert(key.to_owned(), (client, session));
        let Some((earlier, _)) = before.filter(|(_, followed)| *followed == session) else {
            return;
        };
        for waiting in &mut self.waiting {
            if waiting.session() == Some(session) && waiting.asker.is_some_and(|asker| asker.client == earlier) {
                waiting.asker = Some(Asker { client, here: true });
                // What went out to the earlier connection may not have arrived.
                if let Some(back) = waiting.back.as_mut().filter(|_| earlier != client) {
                    back.heard = None;
                }
            }
        }
    }

    /// Client `client` lost its connection; whether a prompt it was to take back may be told of now.
    pub(crate) fn disconnected(&mut self, client: u64) -> bool {
        let mut released = false;
        for waiting in &mut self.waiting {
            if waiting.asker.is_none_or(|asker| asker.client != client) {
                continue;
            }
            released |= waiting.is_awaited();
            let followed =
                (self.feeds.values()).any(|(held, session)| *held == client && waiting.session() == Some(*session));
            // Without a feed to open again it never hears of the session.
            waiting.asker = followed.then_some(Asker { client, here: false });
        }
        released
    }

    /// Client `client` closed its last feed of the ended session `session`; whether a prompt it was to take back may be
    /// told of now.
    pub(crate) fn left(&mut self, client: u64, session: u64) -> bool {
        let mut released = false;
        for waiting in &mut self.waiting {
            let asked = waiting.asker.is_some_and(|asker| asker.client == client);
            if asked && waiting.back.is_some_and(|back| back.session == session) {
                released |= waiting.is_awaited();
                waiting.asker = None;
            }
        }
        released
    }

    /// The answer that tells client `client` of the end of session `session` goes out at `now`.
    pub(crate) fn heard_end(&mut self, client: u64, session: u64, now: Instant) {
        for waiting in &mut self.waiting {
            let asked = waiting.asker.is_some_and(|asker| asker.client == client);
            if let Some(back) = waiting.back.as_mut().filter(|back| asked && back.session == session) {
                back.heard.get_or_insert(now);
            }
        }
    }

    /// The last answer to client `client` did not go out, so it may know of no end.
    pub(crate) fn went_unheard(&mut self, client: u64) {
        for waiting in &mut self.waiting {
            if waiting.asker.is_some_and(|asker| asker.client == client)
                && let Some(back) = &mut waiting.back
            {
                back.heard = None;
            }
        }
    }

    /// Lets go of the prompts client `client` handed back, as a later call on their session `session` shows, or where
    /// it names none, a sign of life well after the answer, at `now`.
    pub(crate) fn taken_back(&mut self, client: u64, session: Option<u64>, now: Instant) -> Vec<TakenBack> {
        self.take_back(|waiting| {
            let Some((back, heard)) = waiting.back.and_then(|back| Some((back, back.heard?))) else {
                return false;
            };
            let through = match session {
                Some(session) => back.session == session,
                None => now.saturating_duration_since(heard) >= THROUGH,
            };
            through && waiting.asker.is_some_and(|asker| asker.client == client)
        })
    }

    /// Whether the answer to client `client`, which asks at `now` for a turn of a session by `waited`, gives it back the
    /// prompt of its own that waited there as the session ended; the prompt stays kept until the client has the answer.
    pub(crate) fn asked_back(&mut self, client: u64, waited: (u64, TurnId), now: Instant) -> bool {
        for waiting in &mut self.waiting {
            let asked = waiting.asker.is_some_and(|asker| asker.client == client);
            if let Some(back) = waiting
                .back
                .as_mut()
                .filter(|back| asked && (back.session, back.turn) == waited)
            {
                back.heard.get_or_insert(now);
                return true;
            }
        }
        false
    }

    fn take_back(&mut self, taken: impl Fn(&Waiting) -> bool) -> Vec<TakenBack> {
        let back = (self.waiting.iter().filter(|waiting| taken(waiting)))
            .filter_map(|waiting| {
                let back = waiting.back?;
                Some(TakenBack {
                    key: waiting.head.key.clone(),
                    told: waiting.told,
                    waited: (back.session, back.turn),
                })
            })
            .collect();
        self.let_go(taken);
        back
    }
}

#[cfg(test)]
mod tests;
