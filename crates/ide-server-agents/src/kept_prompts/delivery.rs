//! Where a kept prompt stands on its way to an agent, and apart from that what the disk holds of it.

use std::time::Instant;

use ide_session::TurnId;

/// Where a prompt stands on its way; what is unclear stays so until it is let go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Delivery {
    /// It goes as `turn` of `session`, in this run of the server.
    Queued {
        session: u64,
        turn: TurnId,
        asker: Option<Asker>,
    },
    /// It waits for its conversation to run again.
    Resting { asker: Option<Asker> },
    /// Nobody can tell whether its agent took it, or its client gives it back: it never goes again by itself.
    Unclear {
        /// Set while the client may take it back.
        back: Option<Back>,
        /// The session whose thread tells that it is unclear.
        told: Option<u64>,
    },
}

/// The client that takes a prompt's text back where the session ends before it went; the iPhone's prompts and the
/// messages into a turn have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Asker {
    pub(super) client: u64,
    /// Whether it is still connected.
    pub(super) here: bool,
}

/// A prompt that waited as its agent ended, so its client gives its text back to the user as it hears of the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Back {
    pub(super) session: u64,
    pub(super) turn: TurnId,
    pub(super) asker: Asker,
    /// When the answer that tells the client of the end went out.
    pub(super) heard: Option<Instant>,
}

impl Delivery {
    pub(super) fn new(queued: Option<(u64, TurnId)>, client: Option<u64>) -> Delivery {
        let asker = client.map(|client| Asker { client, here: true });
        match queued {
            Some((session, turn)) => Delivery::Queued { session, turn, asker },
            None => Delivery::Resting { asker },
        }
    }

    /// It goes as `turn` of `session`; false for an unclear one, which goes nowhere.
    pub(super) fn queue(&mut self, (session, turn): (u64, TurnId)) -> bool {
        match *self {
            Delivery::Queued { asker, .. } | Delivery::Resting { asker } => {
                *self = Delivery::Queued { session, turn, asker };
                true
            }
            Delivery::Unclear { .. } => false,
        }
    }

    /// Its session took it no further, so it waits for its conversation to run again.
    pub(super) fn rest(&mut self) {
        match *self {
            Delivery::Queued { asker, .. } => *self = Delivery::Resting { asker },
            Delivery::Resting { .. } | Delivery::Unclear { .. } => {}
        }
    }

    /// Its session ended before it went, and its client, which `follows` the session or lost its connection, gives it
    /// back to the user; false where it has no such client.
    pub(super) fn hand_back(&mut self, follows: impl Fn(u64) -> bool) -> bool {
        match *self {
            Delivery::Queued {
                session,
                turn,
                asker: Some(asker),
            } if !asker.here || follows(asker.client) => {
                let back = Back {
                    session,
                    turn,
                    asker,
                    heard: None,
                };
                *self = Delivery::Unclear {
                    back: Some(back),
                    told: None,
                };
                true
            }
            Delivery::Queued { .. } | Delivery::Resting { .. } | Delivery::Unclear { .. } => false,
        }
    }

    /// The thread of session `session` tells that it is unclear; whether it was not so before.
    pub(super) fn tell_unclear(&mut self, session: u64) -> bool {
        match self {
            Delivery::Unclear { told, .. } => {
                *told = Some(session);
                false
            }
            Delivery::Queued { .. } | Delivery::Resting { .. } => {
                *self = Delivery::Unclear {
                    back: None,
                    told: Some(session),
                };
                true
            }
        }
    }

    /// The thread of session `session`, which nobody saw, told nothing.
    pub(super) fn untell(&mut self, session: u64) {
        if let Delivery::Unclear { told, .. } = self {
            told.take_if(|told| *told == session);
        }
    }

    /// Client `earlier` of session `session` is `client` by now, and connected.
    pub(super) fn came_back(&mut self, session: u64, earlier: u64, client: u64) {
        let now = Asker { client, here: true };
        match self {
            Delivery::Queued {
                session: queued,
                asker: Some(asker),
                ..
            } if *queued == session && asker.client == earlier => *asker = now,
            Delivery::Unclear { back: Some(back), .. } if back.session == session && back.asker.client == earlier => {
                back.asker = now;
                // What went out to the earlier connection may not have arrived.
                if earlier != client {
                    back.heard = None;
                }
            }
            Delivery::Queued { .. } | Delivery::Resting { .. } | Delivery::Unclear { .. } => {}
        }
    }

    /// Client `client` lost its connection, and comes back only to a session it `follows`; whether the prompt waited
    /// for it alone.
    pub(super) fn disconnected(&mut self, client: u64, follows: impl Fn(u64) -> bool) -> bool {
        let awaited = self.is_awaited();
        let away = Asker { client, here: false };
        match self {
            Delivery::Queued { session, asker, .. } if asker.is_some_and(|asker| asker.client == client) => {
                *asker = follows(*session).then_some(away);
                false
            }
            Delivery::Resting { asker } => {
                asker.take_if(|asker| asker.client == client);
                false
            }
            Delivery::Unclear { back, .. } => match back {
                Some(known) if known.asker.client == client => {
                    match follows(known.session) {
                        true => known.asker = away,
                        false => *back = None,
                    }
                    awaited
                }
                Some(_) | None => false,
            },
            Delivery::Queued { .. } => false,
        }
    }

    /// Nobody takes it back from session `session` any more, of client `client` alone where one is named; whether the
    /// prompt waited for that.
    pub(super) fn drop_back(&mut self, session: u64, client: Option<u64>) -> bool {
        let awaited = self.is_awaited();
        let Delivery::Unclear { back, .. } = self else {
            return false;
        };
        let dropped =
            back.take_if(|back| back.session == session && client.is_none_or(|client| back.asker.client == client));
        dropped.is_some() && awaited
    }

    /// The turn of session `session` it goes as.
    pub(super) fn turn_in(&self, session: u64) -> Option<TurnId> {
        match self {
            Delivery::Queued {
                session: queued, turn, ..
            } if *queued == session => Some(*turn),
            Delivery::Queued { .. } | Delivery::Resting { .. } | Delivery::Unclear { .. } => None,
        }
    }

    pub(super) fn is_queued(&self) -> bool {
        matches!(self, Delivery::Queued { .. })
    }

    pub(super) fn is_resting(&self) -> bool {
        matches!(self, Delivery::Resting { .. })
    }

    pub(super) fn is_unclear(&self) -> bool {
        matches!(self, Delivery::Unclear { .. })
    }

    pub(super) fn is_told_in(&self, session: u64) -> bool {
        matches!(self, Delivery::Unclear { told: Some(told), .. } if *told == session)
    }

    /// What its client is to take back.
    pub(super) fn back(&self) -> Option<&Back> {
        match self {
            Delivery::Unclear { back, .. } => back.as_ref(),
            Delivery::Queued { .. } | Delivery::Resting { .. } => None,
        }
    }

    /// [`Delivery::back`] where the client is `client`.
    pub(super) fn back_of(&mut self, client: u64) -> Option<&mut Back> {
        match self {
            Delivery::Unclear { back, .. } => back.as_mut().filter(|back| back.asker.client == client),
            Delivery::Queued { .. } | Delivery::Resting { .. } => None,
        }
    }

    /// Whether its client is about to take it back.
    fn is_awaited(&self) -> bool {
        self.back().is_some_and(|back| back.asker.here)
    }

    /// Whether the next session at its place takes it up: it waits for one, or no thread told yet that it is unclear.
    pub(super) fn is_due(&self) -> bool {
        match self {
            Delivery::Queued { .. } | Delivery::Unclear { told: Some(_), .. } => false,
            Delivery::Resting { .. } => true,
            Delivery::Unclear { told: None, .. } => !self.is_awaited(),
        }
    }
}

/// What the disk holds of a prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OnDisk {
    /// Nothing, as nothing answered for it yet.
    Nothing,
    /// Nothing, though it was to be written.
    Missing,
    Current,
    /// It as it was before.
    Outdated,
    /// A file that cannot be read, so only its place is known.
    Damaged,
}

impl OnDisk {
    /// The disk took it as it stands.
    pub(super) fn wrote(&mut self) {
        *self = match self {
            OnDisk::Nothing | OnDisk::Missing | OnDisk::Current | OnDisk::Outdated => OnDisk::Current,
            OnDisk::Damaged => OnDisk::Damaged,
        };
    }

    /// The disk did not take it as it stands.
    pub(super) fn failed(&mut self) {
        *self = match self {
            OnDisk::Nothing | OnDisk::Missing => OnDisk::Missing,
            OnDisk::Current | OnDisk::Outdated => OnDisk::Outdated,
            OnDisk::Damaged => OnDisk::Damaged,
        };
    }

    /// Whether there is a file of it.
    pub(super) fn has_file(self) -> bool {
        match self {
            OnDisk::Nothing | OnDisk::Missing => false,
            OnDisk::Current | OnDisk::Outdated | OnDisk::Damaged => true,
        }
    }

    /// Whether the disk is to take it once it can.
    pub(super) fn is_behind(self) -> bool {
        matches!(self, OnDisk::Missing | OnDisk::Outdated)
    }

    pub(super) fn is_damaged(self) -> bool {
        self == OnDisk::Damaged
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(n: u64) -> TurnId {
        serde_json::from_str(&n.to_string()).expect("a turn")
    }

    fn queued() -> Delivery {
        Delivery::new(Some((1, turn(1))), Some(5))
    }

    fn given_back() -> Delivery {
        let mut delivery = queued();
        assert!(delivery.hand_back(|client| client == 5));
        delivery
    }

    #[test]
    fn a_prompt_rests_between_two_sessions_and_keeps_its_client() {
        let mut delivery = queued();
        assert_eq!(delivery.turn_in(1), Some(turn(1)));
        assert_eq!(delivery.turn_in(2), None);
        assert!(!delivery.is_due());
        delivery.rest();
        assert!(delivery.is_resting() && delivery.is_due());
        assert!(delivery.queue((2, turn(3))));
        assert!(delivery.hand_back(|client| client == 5));
        assert_eq!(
            delivery.back().map(|back| (back.session, back.turn)),
            Some((2, turn(3)))
        );
    }

    #[test]
    fn an_unclear_prompt_never_goes_again() {
        for mut delivery in [queued(), Delivery::new(None, None)] {
            assert!(delivery.tell_unclear(1));
            assert!(!delivery.tell_unclear(2), "the disk knows it already");
            assert!(delivery.is_told_in(2) && !delivery.is_due());
            assert!(!delivery.queue((3, turn(1))));
            delivery.rest();
            assert!(delivery.is_unclear());
            delivery.untell(1);
            assert!(!delivery.is_due(), "another thread told of it");
            delivery.untell(2);
            assert!(delivery.is_due(), "to be told again");
        }
    }

    #[test]
    fn only_a_client_that_hears_of_the_end_gives_a_prompt_back() {
        let mut nobodys = Delivery::new(Some((1, turn(1))), None);
        assert!(!nobodys.hand_back(|_| true) && nobodys.is_queued());
        let mut unfollowed = queued();
        assert!(!unfollowed.hand_back(|_| false) && unfollowed.is_queued());
        let mut away = queued();
        assert!(!away.disconnected(5, |session| session == 1));
        assert!(away.hand_back(|_| false), "it may come back");
        assert!(away.is_due(), "but the prompt does not wait for it");
        let mut left = queued();
        left.disconnected(5, |_| false);
        assert!(!left.hand_back(|_| true), "without a feed it never comes back");
    }

    #[test]
    fn a_prompt_told_as_unclear_may_still_be_taken_back() {
        let mut delivery = given_back();
        assert!(!delivery.is_due());
        assert!(delivery.disconnected(5, |_| true));
        assert!(!delivery.disconnected(5, |_| true), "released once");
        assert!(delivery.is_due());
        delivery.tell_unclear(2);
        delivery.came_back(1, 5, 7);
        assert!(delivery.back_of(5).is_none() && delivery.back_of(7).is_some());
        assert!(delivery.is_told_in(2));
    }

    #[test]
    fn another_connection_may_not_have_heard_the_end() {
        let mut delivery = given_back();
        delivery.back_of(5).unwrap().heard = Some(Instant::now());
        delivery.came_back(1, 5, 5);
        assert!(delivery.back().unwrap().heard.is_some());
        delivery.came_back(1, 5, 7);
        assert!(delivery.back().unwrap().heard.is_none());
    }

    #[test]
    fn a_client_that_leaves_releases_only_its_own_prompt() {
        let mut delivery = given_back();
        assert!(!delivery.drop_back(2, Some(5)) && !delivery.drop_back(1, Some(6)));
        assert!(delivery.drop_back(1, Some(5)));
        assert!(delivery.is_due() && delivery.is_unclear());
        assert!(!delivery.drop_back(1, None));
    }

    #[test]
    fn a_failed_write_is_made_up_for_whether_the_disk_had_the_prompt_or_not() {
        let mut disk = OnDisk::Nothing;
        assert!(!disk.is_behind(), "nobody asked for it yet");
        disk.failed();
        assert!(disk.is_behind() && !disk.has_file());
        disk.wrote();
        assert_eq!(disk, OnDisk::Current);
        disk.failed();
        assert!(disk.is_behind() && disk.has_file());
        disk.failed();
        assert_eq!(disk, OnDisk::Outdated);
        disk.wrote();
        assert!(!disk.is_behind());
    }
}
