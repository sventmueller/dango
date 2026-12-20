//! The handle of a session another process runs, which the tab reaches through `ide_session::Handle`: what it only
//! reads, such as whether the agent is ready or its Remote Control, comes from what the last call off the main thread
//! found, and what changes something goes off the main thread, so the main thread never waits for the server (E430).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockRepairing;
use ide_core::lane::Serial;
use ide_session::manage::ManageCall;
use ide_session::{HandleCall, HandleLink, HandleReply, RemoteControl};
use ide_ui_agent::Unreached;
use objc2::MainThreadMarker;

use super::calls;
use super::lane;
use super::way::Way;

/// How long a read the handle kept stands before the next read asks the server again.
const FRESH: Duration = Duration::from_secs(1);
/// How long a call off the main thread may take that waits for its answer.
const ASK: Duration = Duration::from_secs(10);
/// How long an agent may take for what it answers later, such as rewinding files.
const LATER: Duration = Duration::from_secs(120);

/// What the handle's reads found last, by the call, and which are being asked again.
#[derive(Default)]
pub(super) struct Kept {
    replies: HashMap<String, (HandleReply, Instant)>,
    asking: HashSet<String>,
    /// The changes whose outcome stayed unclear, by the id they went out under, for the next heartbeat (E424).
    unclear: Vec<(String, HandleCall, Instant)>,
}

/// The way from a handle to the session in the other process.
pub(super) struct ServerHandle {
    pub(super) way: Arc<dyn Way>,
    pub(super) id: u64,
    pub(super) kept: Arc<Mutex<Kept>>,
    /// The session's lane, which the handle's changes take in order with its prompts.
    pub(super) lane: Arc<Serial>,
    /// The way back to the tabs on the session, which refresh once a read brings a new answer.
    pub(super) tabs: Option<(crate::leitstand::Back, ide_session::SessionId)>,
}

/// Whether `call` only reads and a kept answer serves; [`HandleCall::HasProcessWork`] decides whether the agent is
/// ended, so it always asks the server.
fn reads(call: &HandleCall) -> bool {
    match call {
        HandleCall::IsReady
        | HandleCall::IsEnded
        | HandleCall::SessionId
        | HandleCall::RemoteControl
        | HandleCall::Usage
        | HandleCall::SharesRemote
        | HandleCall::Commands => true,
        HandleCall::Manage { call, .. } => matches!(**call, ManageCall::Abilities),
        _ => false,
    }
}

impl Kept {
    /// The answer kept for `key`, and whether to ask the server again, which is then noted as under way.
    fn look(&mut self, key: &str, now: Instant) -> (Option<HandleReply>, bool) {
        let kept = self.replies.get(key);
        let stale = kept.is_none_or(|(_, at)| now.duration_since(*at) >= FRESH);
        let ask = stale && self.asking.insert(key.to_owned());
        (kept.map(|(reply, _)| reply.clone()), ask)
    }

    /// Takes in what the server answered for `key`; whether it differs from what was kept.
    fn answered(&mut self, key: &str, reply: Option<HandleReply>, now: Instant) -> bool {
        self.asking.remove(key);
        let Some(reply) = reply else { return false };
        let new = self.replies.get(key).is_none_or(|(kept, _)| *kept != reply);
        self.replies.insert(key.to_owned(), (reply, now));
        new
    }

    /// Takes the changes to ask after again by `now`, letting go of those asked after for as long as `within`, while the
    /// server remembers their ids (F12).
    fn take_unclear(&mut self, now: Instant, within: Duration) -> Vec<(String, HandleCall, Instant)> {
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
        for (_, at) in ServerHandle::lock(kept).replies.values_mut() {
            *at = old;
        }
    }

    /// Whether a change waits for the next heartbeat to ask after it (E424).
    pub(super) fn holds_unclear(kept: &Mutex<Kept>) -> bool {
        !ServerHandle::lock(kept).unclear.is_empty()
    }

    /// After a panic halfway through a change no read is under way any more, so each is asked again.
    fn repair(&mut self) {
        self.asking.clear();
    }
}

impl ServerHandle {
    fn lock(kept: &Mutex<Kept>) -> std::sync::MutexGuard<'_, Kept> {
        kept.lock_repairing("the kept reads of a server session's handle", Kept::repair)
    }
}

type Done = Box<dyn FnOnce(Option<HandleReply>) + Send>;

impl ServerHandle {
    /// Runs `call`, which changes the session, under `once` on `lane`, after the calls before it; an answer that does
    /// not come is asked after under that id, and a call still unclear then is kept for the next heartbeat (E424).
    /// `done` hears the answer, `None` while it stays unclear.
    fn send_once(&self, lane: &Serial, asked: (String, HandleCall, Instant), wait: Duration, done: Done) {
        let done = Arc::new(Mutex::new(Some(done)));
        let job = self.once_job(asked, wait, Arc::clone(&done));
        if lane::run_on(lane, job).is_err() {
            ide_core::diag::report("server", "a session's lane did not take a handle's call");
            if let Some(done) = take(&done) {
                done(None);
            }
        }
    }

    /// The job that asks the call `asked` made under its id at its time until it settles, for `done`; one the server
    /// says stays unclear for good is asked after no more (F12).
    fn once_job(
        &self,
        asked: (String, HandleCall, Instant),
        wait: Duration,
        done: Arc<Mutex<Option<Done>>>,
    ) -> lane::Job {
        let (way, id, kept) = (Arc::clone(&self.way), self.id, Arc::clone(&self.kept));
        Box::new(move || {
            let (once, call, since) = asked;
            let asking = (call.clone(), once.clone());
            calls::asking(
                move || calls::handle(&*way, id, &asking.0, &asking.1, wait),
                move |reply| {
                    if matches!(reply, Err(Unreached::Unanswered)) {
                        Self::lock(&kept).unclear.push((once, call, since));
                    }
                    if let Some(done) = take(&done) {
                        done(reply.ok());
                    }
                },
                calls::ASKS,
            )
        })
    }

    /// Asks again under its id each call whose outcome stayed unclear, on the session's lane (E424).
    pub(super) fn ask_after_unclear(&self) {
        let unclear = Self::lock(&self.kept).take_unclear(Instant::now(), self.way.asks_within());
        for asked in unclear {
            self.send_once(&self.lane, asked, LATER, Box::new(drop));
        }
    }

    /// Sends `call`, which changes the session, and waits for its answer, off the main thread: on the session's lane
    /// thread at once, as it is in order there; from another session's lane, which must not wait on this one, on a
    /// lane of its own; else on the session's lane.
    fn changed(&self, call: HandleCall) -> Option<HandleReply> {
        let (tell, heard) = std::sync::mpsc::channel();
        let done: Done = Box::new(move |reply| {
            let _ = tell.send(reply);
        });
        let asked = (format!("handle-{}", ide_thread::ThreadId::new()), call, Instant::now());
        if self.lane.runs_here() {
            inline(self.once_job(asked, ASK, Arc::new(Mutex::new(Some(done)))));
        } else if std::thread::current().name() == Some(lane::THREAD) {
            let own = Serial::start("server-handle", 1).ok()?;
            self.send_once(&own, asked, ASK, done);
        } else {
            self.send_once(&self.lane, asked, ASK, done);
        }
        heard.recv_timeout(ASK * 4).ok().flatten()
    }
}

/// Runs `job` on the calling thread, waiting out each pause it asks for, as its lane would.
fn inline(job: lane::Job) {
    let mut step = job();
    while let lane::Step::Again(pause, again) = step {
        std::thread::sleep(pause);
        step = again();
    }
}

/// Has the tabs on the session `tabs` names read it again after `delay`.
fn refresh(tabs: Option<(crate::leitstand::Back, ide_session::SessionId)>, delay: Duration) {
    let Some((back, session)) = tabs else { return };
    ide_core::main_thread::main_after(delay, move || {
        back.with(|cx| ide_ui_agent::session_changed(cx.agent(), session));
    });
}

fn take(done: &Mutex<Option<Done>>) -> Option<Done> {
    done.lock_repairing("a handle call's answer", |_| {}).take()
}

impl HandleLink for ServerHandle {
    fn call(&self, call: HandleCall) -> Option<HandleReply> {
        if !reads(&call) {
            if MainThreadMarker::new().is_none() {
                if call.reads() {
                    return self.way.handle(self.id, &call, ASK);
                }
                return self.changed(call);
            }
            ide_core::diag::report(
                "server",
                "a handle's call that changes something was sent without its answer",
            );
            self.call_then(call, Box::new(drop));
            return None;
        }
        let key = serde_json::to_string(&call).ok()?;
        let (kept, ask) = Self::lock(&self.kept).look(&key, Instant::now());
        if ask {
            let (way, id, store) = (Arc::clone(&self.way), self.id, Arc::clone(&self.kept));
            let tabs = self.tabs.clone();
            crate::server_link::off_main(move || {
                let reply = way.handle(id, &call, calls::READ);
                let underway = matches!(reply, Some(HandleReply::RemoteControl(RemoteControl::Connecting)));
                let new = Self::lock(&store).answered(&key, reply, Instant::now());
                if new {
                    refresh(tabs.clone(), Duration::ZERO);
                }
                // The server reports no event when Remote Control finishes connecting, so the tabs look again.
                if underway {
                    refresh(tabs, FRESH);
                }
            });
        }
        kept
    }

    fn call_then(&self, call: HandleCall, done: Done) {
        if !call.reads() {
            let asked = (format!("handle-{}", ide_thread::ThreadId::new()), call, Instant::now());
            let (kept, tabs) = (Arc::clone(&self.kept), self.tabs.clone());
            let done: Done = Box::new(move |reply| {
                Kept::forget_reads(&kept);
                refresh(tabs, Duration::ZERO);
                done(reply);
            });
            return self.send_once(&self.lane, asked, LATER, done);
        }
        let (way, id) = (Arc::clone(&self.way), self.id);
        let after_changes = matches!(call, HandleCall::Manage { .. });
        let done = Arc::new(Mutex::new(Some(done)));
        let answered = Arc::clone(&done);
        let read = move || {
            crate::server_link::off_main(move || {
                if let Some(done) = take(&answered) {
                    done(way.handle(id, &call, LATER));
                }
            });
        };
        if !after_changes {
            return read();
        }
        // The read itself runs beside the lane, as an agent's list of plugins takes seconds a prompt should not wait.
        let job: lane::Job = Box::new(move || {
            read();
            lane::Step::Done
        });
        if lane::run_on(&self.lane, job).is_err()
            && let Some(done) = take(&done)
        {
            done(None);
        }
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

    #[test]
    fn only_what_reads_is_served_from_what_was_kept() {
        assert!(reads(&HandleCall::RemoteControl));
        assert!(!reads(&HandleCall::SetRemoteControl(true)));
        assert!(!reads(&HandleCall::Authenticate("m".into())));
        let place = ide_session::manage::PlaceSpec {
            cwd: "/p".into(),
            styles: None,
        };
        let manage = |call| HandleCall::Manage {
            place: place.clone(),
            call: Box::new(call),
        };
        assert!(reads(&manage(ManageCall::Abilities)));
        assert!(!reads(&manage(ManageCall::Status)));
    }

    #[test]
    fn a_handle_of_a_session_the_server_does_not_run_gets_no_answer() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("sa-handle");
        let link = ServerHandle {
            way: client,
            id: 9,
            kept: Arc::default(),
            lane: Arc::new(Serial::start("handle-test", 4).unwrap()),
            tabs: None,
        };
        assert_eq!(
            link.call(HandleCall::SetRemoteControl(true)),
            None,
            "off the main thread it waits for the answer"
        );
        let (tell, heard) = std::sync::mpsc::channel();
        link.call_then(
            HandleCall::SessionId,
            Box::new(move |reply| {
                let _ = tell.send(reply);
            }),
        );
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)).ok(), Some(None));
    }

    /// A way that answers every handle call with a flag.
    struct Answering;

    impl Way for Answering {
        fn plain(&self, _: u64, _: &ide_session::Command, _: Duration) -> Result<ide_session::Reply, Unreached> {
            Err(Unreached::Gone)
        }

        fn once(
            &self,
            _: u64,
            _: &str,
            _: &ide_session::Command,
            _: Duration,
        ) -> Option<ide_server::SessionOutcome<ide_session::Reply>> {
            None
        }

        fn handle(&self, _: u64, _: &HandleCall, _: Duration) -> Option<HandleReply> {
            Some(HandleReply::Flag(true))
        }

        fn handle_once(
            &self,
            _: u64,
            _: &str,
            _: &HandleCall,
            _: Duration,
        ) -> Option<ide_server::SessionOutcome<HandleReply>> {
            Some(ide_server::SessionOutcome::Answered(HandleReply::Flag(true)))
        }

        fn end(&self, _: u64, _: Duration) {}
    }

    #[test]
    fn the_first_question_for_running_work_waits_for_the_servers_answer() {
        let link = ServerHandle {
            way: Arc::new(Answering),
            id: 3,
            kept: Arc::default(),
            lane: Arc::new(Serial::start("handle-test", 4).unwrap()),
            tabs: None,
        };
        assert_eq!(
            link.call(HandleCall::IsReady),
            None,
            "a read answers from what was kept"
        );
        assert_eq!(link.call(HandleCall::HasProcessWork), Some(HandleReply::Flag(true)));
        assert_eq!(link.call(HandleCall::Release), Some(HandleReply::Flag(true)));
    }

    #[test]
    fn a_change_waited_for_on_the_sessions_own_lane_runs_there_at_once_in_its_place() {
        let link = Arc::new(ServerHandle {
            way: Arc::new(Answering),
            id: 3,
            kept: Arc::default(),
            lane: Arc::new(Serial::start(lane::THREAD, 4).unwrap()),
            tabs: None,
        });
        let (tell, heard) = std::sync::mpsc::channel();
        let (inside, after) = (Arc::clone(&link), tell.clone());
        let first: lane::Job = Box::new(move || {
            let reply = inside.call(HandleCall::SetRemoteControl(true));
            after.send(("change", reply)).unwrap_or_default();
            lane::Step::Done
        });
        lane::run_on(&link.lane, first).unwrap();
        lane::run_on(
            &link.lane,
            Box::new(move || {
                tell.send(("next", None)).unwrap_or_default();
                lane::Step::Done
            }),
        )
        .unwrap();
        let order: Vec<_> = (0..2).map(|_| heard.recv_timeout(ASK).unwrap()).collect();
        assert_eq!(
            order,
            vec![("change", Some(HandleReply::Flag(true))), ("next", None)],
            "no wait on itself, and the call after it stays after it"
        );
    }
}
