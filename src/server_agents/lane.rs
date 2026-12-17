//! The calls to a server's session in the order the tabs made them, each session on a thread of its own, so the main
//! thread never waits for a server (E430) and what one session waits for holds up no other (R160). A call the server
//! still runs is asked after again once a pause passed, the calls after it waiting their turn; the lane waits for
//! that on its queue, so a lane let go meanwhile ends at once.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use ide_core::lane::{Serial, Unqueued};
use ide_session::SessionId;

pub(super) use ide_core::lane::{SerialJob as Job, Step};

/// How many calls may wait for one session before the next is turned down (E435).
pub(super) const DEPTH: usize = 256;

/// Why a call did not join its session's lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refused {
    /// Too many calls wait for the session.
    Full,
    /// No thread could be started for it.
    NoThread,
}

/// The lanes of the sessions the tabs reach in a server, by the app's id of the session; a session's handle holds its
/// lane too, so what it changes keeps its place among the session's calls.
#[derive(Default)]
pub(super) struct Lanes {
    lanes: RefCell<HashMap<SessionId, Arc<Serial>>>,
}

impl Lanes {
    /// Runs `job` on `session`'s lane after the calls before it, starting the lane on the first.
    pub(super) fn run(&self, session: SessionId, job: Job) -> Result<(), Refused> {
        let job = match self.lanes.borrow().get(&session) {
            Some(lane) => match lane.run(job) {
                Ok(()) => return Ok(()),
                Err(Unqueued::Full) => return Err(Refused::Full),
                Err(Unqueued::Ended(job)) => job,
            },
            None => job,
        };
        let lane = start()?;
        lane.run(job).map_err(|_| Refused::NoThread)?;
        self.lanes.borrow_mut().insert(session, lane);
        Ok(())
    }

    /// The lane of `session`, started if it has none.
    pub(super) fn lane(&self, session: SessionId) -> Result<Arc<Serial>, Refused> {
        if let Some(lane) = self.lanes.borrow().get(&session) {
            return Ok(Arc::clone(lane));
        }
        let lane = start()?;
        self.lanes.borrow_mut().insert(session, Arc::clone(&lane));
        Ok(lane)
    }

    /// Lets `session`'s lane end once the calls on it ran and no handle holds it any more.
    pub(super) fn close(&self, session: SessionId) {
        self.lanes.borrow_mut().remove(&session);
    }
}

/// The name of the threads of the sessions' lanes.
pub(super) const THREAD: &str = "server-session";

fn start() -> Result<Arc<Serial>, Refused> {
    Serial::start(THREAD, DEPTH)
        .map(Arc::new)
        .map_err(|_| Refused::NoThread)
}

/// Queues `job` on `lane`, as [`Lanes::run`] does.
pub(super) fn run_on(lane: &Serial, job: Job) -> Result<(), Refused> {
    lane.run(job).map_err(|unqueued| match unqueued {
        Unqueued::Full => Refused::Full,
        Unqueued::Ended(_) => Refused::NoThread,
    })
}

/// Runs `job` on a lane of its own, which ends with it, as a start before its session has a lane.
pub(super) fn alone(job: Job) -> Result<(), Refused> {
    ide_core::lane::alone("server-start", job).map_err(|_| Refused::NoThread)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_calls_of_one_session_run_in_the_order_they_came() {
        let lanes = Lanes::default();
        let (tell, heard) = channel();
        let session = SessionId::new(7);
        for n in 0..50 {
            let tell = tell.clone();
            lanes
                .run(
                    session,
                    Box::new(move || {
                        tell.send(n).unwrap_or_default();
                        Step::Done
                    }),
                )
                .unwrap();
        }
        let order: Vec<i32> = (0..50)
            .map(|_| heard.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(order, (0..50).collect::<Vec<_>>());
    }

    #[test]
    fn a_session_that_waits_holds_up_no_other_and_a_closed_lane_starts_anew() {
        let lanes = Lanes::default();
        let (release, held) = channel::<()>();
        let (tell, heard) = channel();
        lanes
            .run(
                SessionId::new(1),
                Box::new(move || {
                    let _ = held.recv_timeout(Duration::from_secs(5));
                    Step::Done
                }),
            )
            .unwrap();
        let other = tell.clone();
        lanes
            .run(
                SessionId::new(2),
                Box::new(move || {
                    other.send(2).unwrap_or_default();
                    Step::Done
                }),
            )
            .unwrap();
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)).ok(), Some(2));
        release.send(()).unwrap();
        lanes.close(SessionId::new(2));
        lanes
            .run(
                SessionId::new(2),
                Box::new(move || {
                    tell.send(3).unwrap_or_default();
                    Step::Done
                }),
            )
            .unwrap();
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)).ok(), Some(3));
    }

    #[test]
    fn a_lane_turns_down_what_does_not_fit() {
        let lanes = Lanes::default();
        let (release, held) = channel::<()>();
        let session = SessionId::new(3);
        lanes
            .run(
                session,
                Box::new(move || {
                    let _ = held.recv_timeout(Duration::from_secs(5));
                    Step::Done
                }),
            )
            .unwrap();
        let refused = (0..DEPTH + 2)
            .map(|_| lanes.run(session, Box::new(|| Step::Done)))
            .filter(|run| *run == Err(Refused::Full))
            .count();
        assert!(refused >= 1);
        release.send(()).unwrap();
    }

    #[test]
    fn a_call_made_again_after_its_pause_still_comes_before_the_calls_after_it() {
        let lanes = Lanes::default();
        let (tell, heard) = channel();
        let session = SessionId::new(4);
        let (first, again) = (tell.clone(), tell.clone());
        let job: Job = Box::new(move || {
            first.send("first").unwrap_or_default();
            Step::Again(
                Duration::from_millis(20),
                Box::new(move || {
                    again.send("again").unwrap_or_default();
                    Step::Done
                }),
            )
        });
        lanes.run(session, job).unwrap();
        lanes
            .run(
                session,
                Box::new(move || {
                    tell.send("next").unwrap_or_default();
                    Step::Done
                }),
            )
            .unwrap();
        let order: Vec<&str> = (0..3)
            .map(|_| heard.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(order, vec!["first", "again", "next"]);
    }

    #[test]
    fn a_call_alone_is_made_again_after_its_pause() {
        let (tell, heard) = channel();
        let again = tell.clone();
        alone(Box::new(move || {
            tell.send(1).unwrap_or_default();
            Step::Again(
                Duration::from_millis(10),
                Box::new(move || {
                    again.send(2).unwrap_or_default();
                    Step::Done
                }),
            )
        }))
        .unwrap();
        let heard: Vec<i32> = (0..2)
            .map(|_| heard.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(heard, vec![1, 2]);
    }
}
