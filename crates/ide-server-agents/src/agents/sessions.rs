//! What the server keeps of each session beside the registry's driver: one record per session, whose state says whether
//! its agent runs, was released or ended while a checkpoint still takes a turn's end in (E521).

use std::collections::{HashMap, HashSet};

use ide_git::Checkpoint;
use ide_session::{Offer, PortableLaunch, PortablePath, SessionId, SubscriberId, TurnId};
use ide_thread::{Capabilities, Thread};

use super::account::RunsWith;
use super::checkpoints::Closing;
use super::choice::Wanted;
use super::watch::Watched;

pub(super) struct Session {
    /// How it started, so a released one starts again; for a released one with its agent's own session and the thread it
    /// had.
    pub(super) launch: PortableLaunch,
    /// Whether a client on this machine spoke for its folder, which the server knows nothing of.
    pub(super) vouched: bool,
    /// The checkpoints it took, as its feed told them.
    pub(super) checkpoints: Vec<Checkpoint>,
    /// The model and effort a new session still waits to be offered.
    pub(super) wanted: Option<Wanted>,
    pub(super) watched: Watched,
    /// The account its agent runs with, for one of this machine's own accounts.
    pub(super) account: Option<RunsWith>,
    /// The subscribers each client holds, dropped when it goes away.
    followers: HashSet<(u64, SubscriberId)>,
    state: State,
}

enum State {
    Running(Running),
    Parked(Box<Parked>),
    Closing(Box<Closing>),
}

/// What a session has only while its agent runs.
#[derive(Default)]
pub(super) struct Running {
    /// The server's own subscriber, which keeps it alive while no client follows it.
    pub(super) keeper: Option<SubscriberId>,
    /// The turns whose end is being recorded in their checkpoint.
    pub(super) finishing: HashSet<TurnId>,
}

/// What the agent of a released session offered then, which the iPhone's picker shows while it sleeps.
#[derive(Default)]
pub(super) struct Parked {
    /// What Claude's CLI offered.
    pub(super) offer: Option<Offer>,
    /// The modes and settings an ACP agent reported.
    pub(super) settings: Option<Capabilities>,
}

impl Session {
    fn new(launch: PortableLaunch, vouched: bool, state: State) -> Session {
        Session {
            launch,
            vouched,
            checkpoints: Vec::new(),
            wanted: None,
            watched: Watched::default(),
            account: None,
            followers: HashSet::new(),
            state,
        }
    }

    pub(super) fn running(&self) -> Option<&Running> {
        match &self.state {
            State::Running(running) => Some(running),
            State::Parked(_) | State::Closing(_) => None,
        }
    }

    pub(super) fn running_mut(&mut self) -> Option<&mut Running> {
        match &mut self.state {
            State::Running(running) => Some(running),
            State::Parked(_) | State::Closing(_) => None,
        }
    }

    /// What its agent offered, while it is released.
    pub(super) fn parked(&self) -> Option<&Parked> {
        match &self.state {
            State::Parked(parked) => Some(parked),
            State::Running(_) | State::Closing(_) => None,
        }
    }

    fn closing(&self) -> Option<&Closing> {
        match &self.state {
            State::Closing(closing) => Some(closing),
            State::Running(_) | State::Parked(_) => None,
        }
    }

    /// What its conversation was called when it was released.
    pub(super) fn title(&self) -> &str {
        self.launch.thread.as_ref().map_or("", Thread::title)
    }

    /// The conversation it was started to go on with; none for a rewind, which goes on in a conversation of its own.
    pub(super) fn conversation(&self) -> Option<&str> {
        let launch = &self.launch;
        if matches!(launch.path, PortablePath::Claude { rewind: Some(_), .. }) {
            return None;
        }
        launch.resume.as_deref().or(launch.session_id.as_deref())
    }

    /// Whether the end of a turn is being recorded in its checkpoint.
    pub(super) fn is_finishing(&self) -> bool {
        self.running().is_some_and(|running| !running.finishing.is_empty())
    }

    /// Takes in that its agent ended for now, `resume` the agent's own id of it, and that it starts again with `thread`.
    pub(super) fn park(&mut self, resume: Option<String>, thread: Thread, parked: Parked) {
        self.launch.resume = resume;
        self.launch.session_id = None;
        self.launch.thread = Some(thread);
        if let PortablePath::Claude { rewind, .. } = &mut self.launch.path {
            *rewind = None;
        }
        self.watched.rest();
        self.state = State::Parked(Box::new(parked));
    }

    /// Takes in that its agent runs again.
    pub(super) fn wake(&mut self) {
        self.state = State::Running(Running::default());
    }

    pub(super) fn follow(&mut self, client: u64, feed: SubscriberId) {
        self.followers.insert((client, feed));
    }

    /// Moves the keyed `feed` to `client`, which took it under its key again, as after a reconnect: the client that held
    /// it before no longer ends it when it goes away.
    pub(super) fn take_over(&mut self, client: u64, feed: SubscriberId) {
        self.followers.retain(|(other, held)| *other == client || *held != feed);
    }

    pub(super) fn unfollow(&mut self, client: u64, feed: SubscriberId) {
        self.followers.remove(&(client, feed));
    }

    pub(super) fn holds(&self, client: u64, feed: SubscriberId) -> bool {
        self.followers.contains(&(client, feed))
    }

    pub(super) fn clients(&self) -> HashSet<u64> {
        self.followers.iter().map(|(client, _)| *client).collect()
    }

    /// Forgets what its last run left, which a job that failed may have left half done.
    fn start_over(&mut self) {
        self.watched = Watched::default();
        self.wanted = None;
        self.followers.clear();
    }
}

/// The records of the server's sessions; one leaves only through [`Sessions::remove`].
#[derive(Default)]
pub(super) struct Sessions(HashMap<SessionId, Session>);

impl Sessions {
    /// Records `session`, which `launch` just started, `vouched` for by a client on this machine or not.
    pub(super) fn started(&mut self, session: SessionId, launch: PortableLaunch, vouched: bool) {
        let running = State::Running(Running::default());
        self.0.insert(session, Session::new(launch, vouched, running));
    }

    /// Records `session` as released, for tests.
    #[cfg(test)]
    pub(super) fn released(&mut self, session: SessionId, launch: PortableLaunch) {
        let parked = State::Parked(Box::default());
        self.0.insert(session, Session::new(launch, false, parked));
    }

    /// The session, unless it ended.
    pub(super) fn get(&self, session: SessionId) -> Option<&Session> {
        self.0.get(&session).filter(|record| record.closing().is_none())
    }

    /// The session, unless it ended.
    pub(super) fn get_mut(&mut self, session: SessionId) -> Option<&mut Session> {
        self.0.get_mut(&session).filter(|record| record.closing().is_none())
    }

    pub(super) fn contains(&self, session: SessionId) -> bool {
        self.get(session).is_some()
    }

    /// The session, while it is released.
    pub(super) fn parked(&self, session: SessionId) -> Option<&Session> {
        self.0.get(&session).filter(|record| record.parked().is_some())
    }

    pub(super) fn all_parked(&self) -> impl Iterator<Item = (SessionId, &Session)> {
        (self.0.iter())
            .filter(|(_, record)| record.parked().is_some())
            .map(|(session, record)| (*session, record))
    }

    /// The ended sessions whose checkpoints still take the ends of their turns in.
    pub(super) fn all_closing(&self) -> impl Iterator<Item = &Closing> {
        self.0.values().filter_map(Session::closing)
    }

    /// The ended `session` while its checkpoints still take the ends of its turns in.
    pub(super) fn closing_mut(&mut self, session: SessionId) -> Option<&mut Closing> {
        match &mut self.0.get_mut(&session)?.state {
            State::Closing(closing) => Some(closing),
            State::Running(_) | State::Parked(_) => None,
        }
    }

    /// Takes in that `session` ended, but stays until `closing` is done; nobody follows it or waits for its offer.
    pub(super) fn close(&mut self, session: SessionId, closing: Closing) {
        if let Some(record) = self.0.get_mut(&session) {
            record.start_over();
            record.state = State::Closing(Box::new(closing));
        }
    }

    /// Lets go of everything kept of `session`, whatever its state.
    pub(super) fn remove(&mut self, session: SessionId) -> Option<Session> {
        self.0.remove(&session)
    }

    pub(super) fn follows(&self, client: u64, session: SessionId) -> bool {
        (self.get(session)).is_some_and(|record| record.followers.iter().any(|(follower, _)| *follower == client))
    }

    /// The feeds `client` held, which it no longer does.
    pub(super) fn leave(&mut self, client: u64) -> Vec<(SessionId, SubscriberId)> {
        let mut left = Vec::new();
        for (session, record) in &mut self.0 {
            record.followers.retain(|(follower, feed)| {
                let its = *follower == client;
                if its {
                    left.push((*session, *feed));
                }
                !its
            });
        }
        left
    }

    /// Settles what a job that failed over `session` left: a released one starts over, any other is gone.
    pub(super) fn recover(&mut self, session: SessionId) {
        match self.0.get_mut(&session).filter(|record| record.parked().is_some()) {
            Some(record) => record.start_over(),
            None => drop(self.remove(session)),
        }
    }

    /// What a failed book leaves its successor: the released sessions, which hold no process.
    pub(super) fn left_by_a_failed_book(self) -> Sessions {
        let mut parked = self.0;
        parked.retain(|_, record| record.parked().is_some());
        parked.values_mut().for_each(Session::start_over);
        Sessions(parked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch() -> PortableLaunch {
        serde_json::from_value(serde_json::json!({
            "path": {"claude": {"program": "claude"}},
            "folder": "/w",
        }))
        .expect("a launch")
    }

    fn feed(number: u64) -> SubscriberId {
        serde_json::from_value(serde_json::json!(number)).expect("a subscriber")
    }

    #[test]
    fn a_subscriber_taken_again_under_its_key_belongs_to_the_client_that_took_it() {
        let session = SessionId::new(1);
        let mut sessions = Sessions::default();
        sessions.started(session, launch(), false);
        let record = sessions.get_mut(session).expect("runs");
        record.follow(1, feed(3));
        record.follow(1, feed(4));
        record.follow(2, feed(3));
        record.take_over(2, feed(3));
        assert!(!record.holds(1, feed(3)) && record.holds(1, feed(4)) && record.holds(2, feed(3)));
        assert_eq!(sessions.leave(1), [(session, feed(4))]);
        assert!(!sessions.follows(1, session) && sessions.follows(2, session));
    }

    #[test]
    fn a_failed_job_leaves_nothing_of_a_running_session_and_a_released_one_to_start_again() {
        let (running, released) = (SessionId::new(1), SessionId::new(2));
        let mut sessions = Sessions::default();
        sessions.started(running, launch(), true);
        sessions.released(released, launch());
        for session in [running, released] {
            sessions.get_mut(session).expect("known").follow(1, feed(3));
            sessions.recover(session);
        }
        assert!(sessions.remove(running).is_none());
        assert!(sessions.parked(released).is_some() && !sessions.follows(1, released));
    }

    #[test]
    fn a_failed_book_leaves_its_released_sessions_alone() {
        let (running, released) = (SessionId::new(1), SessionId::new(2));
        let mut sessions = Sessions::default();
        sessions.started(running, launch(), false);
        sessions.released(released, launch());
        let left = sessions.left_by_a_failed_book();
        assert!(!left.contains(running) && left.parked(released).is_some());
    }
}
