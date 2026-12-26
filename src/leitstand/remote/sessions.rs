//! The registry of the factory in the server as the AI tabs reach it: the tab on an order's session and the user's
//! own Claude sessions started from it. The server numbers these sessions after [`ide_wire::FACTORY_SESSIONS`], so they never meet
//! the app's own or the server's agent sessions, and takes their commands as those of every session. As with the server's
//! agent sessions, a tab reads what the app keeps of the session and every call goes off the main thread on the session's
//! lane (E430), the factory's events starting the reads.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_core::lane::Step;
use ide_factory::RequestId;
use ide_leitstand::wire::{Call, StartedSession, TabEvent};
use ide_remote::path_map::PathMap;
use ide_server::{Client, Expected, Front, SessionOutcome, Turn};
use ide_server_sessions::numbers::{session_of, there_of};
use ide_session::{
    Command, Driver, Handle, HandleCall, HandleReply, Launch, LaunchError, PathKind, Reply, SessionId, SubscriberId,
};
use ide_ui_agent::{Link, Then, Unreached};
use ide_wire::Content;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::server_agents::{Served, Way};
use crate::window::AppContext;
use crate::window::Back;

/// How long a call of the factory's session may take.
const WAIT: Duration = Duration::from_secs(10);

/// How often a start that went unanswered is asked after under its id.
const STARTS: usize = 3;

/// The factory's registry in the server, as the AI tabs reach it.
pub(crate) fn factory_sessions(back: Back) -> Rc<dyn ide_ui_agent::Sessions> {
    factory_sessions_in(back, None)
}

/// The factory's registry in the server of the remote workspaces' machine in `slot`.
pub(crate) fn host_factory_sessions(back: Back, slot: u64) -> Rc<dyn ide_ui_agent::Sessions> {
    factory_sessions_in(back, Some(slot))
}

fn factory_sessions_in(back: Back, slot: Option<u64>) -> Rc<dyn ide_ui_agent::Sessions> {
    let Some(served) = back.with(|cx| Served::new(&**cx)) else {
        return Rc::new(Gone);
    };
    Rc::new(FactorySessions { back, served, slot })
}

struct FactorySessions {
    back: Back,
    served: Served,
    /// The machine whose server runs the sessions; `None` for the own server.
    slot: Option<u64>,
}

/// The server's number of the tabs' session `session`.
pub(super) fn there(session: SessionId) -> u64 {
    there_of(session).map_or(session.get(), |(_, id)| id)
}

/// The way to the factory's session `session` and its number there, while its server answers.
pub(crate) fn factory_way(cx: &AppContext, session: SessionId) -> Option<(Arc<dyn Way>, u64)> {
    let slot = there_of(session).map(|(slot, _)| slot);
    let way: Arc<dyn Way> = Arc::new(factory_of(cx, slot)?);
    Some((way, there(session)))
}

/// The factory in the own server, or in that of the machine in `slot`, with the paths of the copy there.
fn factory_of(cx: &AppContext, slot: Option<u64>) -> Option<Factory> {
    match slot {
        Some(slot) => {
            let there = cx.leitstand_runtime().remote().hosts().there_in(cx, slot)?;
            Some(Factory {
                client: there.client,
                map: there.map,
            })
        }
        None => Some(Factory {
            client: cx.server().client()?,
            map: None,
        }),
    }
}

/// The tabs' session of the server's answer to starting one; no answer means the server cannot be reached.
pub(super) fn started(answer: Option<Result<u64, LaunchError>>) -> Result<SessionId, LaunchError> {
    let started = answer.unwrap_or_else(|| {
        Err(LaunchError::Start(
            splat_i18n::t("Der Server ist nicht erreichbar.").into(),
        ))
    });
    started.map(SessionId::new)
}

/// The way to the sessions of a factory in a server, the paths moved for a remote machine's.
pub(super) struct Factory {
    pub(super) client: Arc<Client>,
    pub(super) map: Option<PathMap>,
}

/// `value` once its paths were moved to the other side; a failure is reported.
fn moved<T>(value: serde_json::Result<T>) -> Option<T> {
    value
        .inspect_err(|error| ide_core::diag::report("moving the paths of an order's session", error))
        .ok()
}

impl Factory {
    /// `value`, which came from there, with the paths as on this Mac.
    fn here<T: Serialize + DeserializeOwned>(&self, value: T) -> Option<T> {
        match &self.map {
            Some(map) => moved(Content::of(&value).and_then(|value| ide_factory_client::incoming(&value, map))),
            None => Some(value),
        }
    }

    /// [`Factory::here`] of what a call under an id came to.
    fn outcome_here<T: Serialize + DeserializeOwned>(&self, outcome: SessionOutcome<T>) -> SessionOutcome<T> {
        match outcome {
            SessionOutcome::Answered(reply) => self.here(reply).map_or_else(
                || SessionOutcome::Unreadable("its paths cannot be moved here".to_owned()),
                SessionOutcome::Answered,
            ),
            outcome => outcome,
        }
    }

    /// What of `call` crosses to the server: the call itself for the own one, else the one with the paths there.
    fn crossing<'a, T: Serialize + DeserializeOwned + Clone>(&self, call: &'a T) -> Option<Cow<'a, T>> {
        match &self.map {
            Some(map) => {
                moved(ide_factory_client::outgoing(call, map).and_then(serde_json::from_value)).map(Cow::Owned)
            }
            None => Some(Cow::Borrowed(call)),
        }
    }

    fn ask<T: DeserializeOwned>(&self, call: &Call, wait: Duration) -> Result<T, Unreached> {
        ide_factory_client::asked(&self.client, self.map.as_ref(), call, wait)
    }

    /// Tells the factory `call`, whose answer is nothing.
    fn tell(&self, call: &Call) {
        if let Err(why) = self.ask::<serde_json::Value>(call, WAIT) {
            ide_factory_client::unanswered(&call.name(), why);
        }
    }
}

impl Way for Factory {
    fn plain(&self, id: u64, command: &Command, wait: Duration) -> Result<Reply, Unreached> {
        let command = self.crossing(command).ok_or(Unreached::Mismatch)?;
        let reply = Way::plain(&*self.client, id, &command, wait)?;
        self.here(reply).ok_or(Unreached::Mismatch)
    }

    fn once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> Option<SessionOutcome<Reply>> {
        let command = self.crossing(command)?;
        Some(self.outcome_here(self.client.command_once(id, once, &command, wait)))
    }

    fn runs_once(&self) -> bool {
        true
    }

    fn asks_within(&self) -> Duration {
        Way::asks_within(&*self.client)
    }

    fn handle(&self, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply> {
        let call = self.crossing(call)?;
        Way::handle(&*self.client, id, &call, wait).and_then(|reply| self.here(reply))
    }

    fn handle_once(
        &self,
        id: u64,
        once: &str,
        call: &HandleCall,
        wait: Duration,
    ) -> Option<SessionOutcome<HandleReply>> {
        let call = self.crossing(call)?;
        Some(self.outcome_here(self.client.handle_once(id, once, &call, wait)))
    }

    fn running(&self, _resume: &str, _wait: Duration) -> Result<Option<u64>, Unreached> {
        Ok(None)
    }

    fn end(&self, id: u64, wait: Duration) {
        Way::end(&*self.client, id, wait);
    }

    fn turn(&self, front: &Front) -> Option<Turn> {
        Some(self.client.turns().take(front))
    }

    fn expect_turn(&self, front: &Front) -> Option<Expected> {
        Some(self.client.turns().expect(front))
    }

    fn is_open(&self) -> bool {
        self.client.is_open()
    }
}

impl FactorySessions {
    fn session_of(&self, id: u64) -> SessionId {
        match self.slot {
            Some(slot) => session_of(slot, id),
            None => SessionId::new(id),
        }
    }

    /// Tells the factory `event` of `session` after the calls before it.
    fn tell_tab(&self, session: SessionId, event: TabEvent) {
        let id = SessionId::new(there(session));
        let call = Call::Tab { id, event };
        match self.back.with(|cx| factory_of(cx, self.slot)).flatten() {
            Some(factory) => self.served.on_lane(session, move || factory.tell(&call)),
            None => ide_factory_client::unanswered(&call.name(), Unreached::Unreachable),
        }
    }
}

impl ide_ui_agent::Sessions for FactorySessions {
    fn command(&self, session: SessionId, command: Command) -> Option<Reply> {
        self.served.ask(session, command).ok()
    }

    fn ask(&self, session: SessionId, command: Command) -> Result<Reply, Unreached> {
        self.served.ask(session, command)
    }

    fn ask_then(
        &self,
        session: SessionId,
        command: Command,
        once: Option<String>,
        done: Then<Result<Reply, Unreached>>,
    ) {
        self.served.ask_then(session, command, once, done);
    }

    fn subscribe_then(&self, session: SessionId, done: Then<Option<(SubscriberId, PathKind)>>) {
        self.served.subscribe_then(session, done);
    }

    fn with_local_driver(&self, _session: SessionId, _f: &mut dyn FnMut(&mut Driver)) -> bool {
        false
    }

    fn handle(&self, session: SessionId) -> Option<Handle> {
        self.served.handle(session)
    }

    fn outlives_app(&self, _session: SessionId) -> bool {
        true
    }

    fn link(&self, session: SessionId) -> Link {
        self.served.link(session)
    }

    /// The factory's calls run once in every server this app speaks to, also while its connection is away, when a prompt
    /// whose answer was lost waits for the next one.
    fn runs_once(&self, _session: SessionId) -> bool {
        true
    }

    fn asks_within(&self, session: SessionId) -> Duration {
        self.served.asks_within(session)
    }

    fn read_again(&self, session: SessionId) {
        self.served.read_again(session);
    }

    fn start(&self, _launch: Launch) -> Result<SessionId, LaunchError> {
        Err(LaunchError::Start(
            splat_i18n::t("Diese Sitzung kann nicht im Server laufen.").into(),
        ))
    }

    fn start_then(&self, launch: Launch, done: Then<Result<SessionId, LaunchError>>) {
        let portable = match self.slot {
            Some(_) => ide_remote::registry::path_map(&launch.folder).and_then(|map| launch.portable_there(&map)),
            None => launch.portable(),
        };
        let Some(portable) = portable else {
            return done(self.start(launch));
        };
        let Some(factory) = self.back.with(|cx| factory_of(cx, self.slot)).flatten() else {
            return done(started(None));
        };
        let (back, served, slot) = (self.back.clone(), self.served.clone(), self.slot);
        let then = crate::server_agents::on_main(move |(answer, opened): Begun| {
            let starting = FactorySessions { back, served, slot };
            let session = match started(answer) {
                Ok(session) => starting.session_of(there(session)),
                Err(error) => return done(Err(error)),
            };
            if let Some(Ok((opened, kind, learned))) = opened {
                starting.served.prepare(session, opened, kind, learned);
            }
            done(Ok(session));
        });
        let starting = Starting(Some(then));
        let start = Call::StartUserSession {
            launch: Box::new(portable),
            once: ide_factory_client::new_id(),
        };
        let job = Box::new(move || {
            let answer = (0..STARTS)
                .map(|_| factory.ask::<Option<StartedSession>>(&start, WAIT))
                .find(|answer| !matches!(answer, Err(Unreached::Unanswered)))
                .and_then(Result::ok)
                .flatten()
                .map(|started| started.0);
            let Some(Ok(id)) = answer else {
                starting.begun((answer, None));
                return Step::Done;
            };
            crate::server_agents::open(Arc::new(factory), id, move |opened| {
                starting.begun((answer, Some(opened)));
            })
        });
        if let Err(error) = ide_core::lane::alone("server-start", job) {
            ide_core::diag::report("starting a session in the factory", error);
        }
    }

    fn end(&self, session: SessionId) {
        // Its number may name another session now where the server no longer runs it.
        let missing = self.served.link(session) == Link::Missing;
        let way = (!missing)
            .then(|| self.back.with(|cx| factory_way(cx, session)).flatten())
            .flatten();
        let last = way.map(|(way, id)| -> Box<dyn FnOnce() + Send> { Box::new(move || way.end(id, WAIT)) });
        self.served.forget(session, last);
    }

    fn intervened(&self, session: SessionId) {
        self.tell_tab(session, TabEvent::Intervened);
    }

    fn model_switched(&self, session: SessionId, model: &str) {
        self.tell_tab(session, TabEvent::ModelSwitched(model.to_string()));
    }

    fn answered(&self, session: SessionId, request: &str) {
        self.tell_tab(session, TabEvent::Answered(RequestId(request.to_string())));
    }
}

/// A start in the factory as a worker found it: the factory's answer and the feed opened on the session it started.
type Begun = (
    Option<Result<u64, LaunchError>>,
    Option<Result<crate::server_agents::Opening, Unreached>>,
);

/// The tab's answer to a start; dropped before anything came, as with a worker that never ran, it says that nothing
/// started.
struct Starting<F: FnOnce(Begun)>(Option<F>);

impl<F: FnOnce(Begun)> Starting<F> {
    fn begun(mut self, begun: Begun) {
        if let Some(then) = self.0.take() {
            then(begun);
        }
    }
}

impl<F: FnOnce(Begun)> Drop for Starting<F> {
    fn drop(&mut self) {
        if let Some(then) = self.0.take() {
            then((None, None));
        }
    }
}

/// The registry once the app's context is gone, which has no session.
struct Gone;

impl ide_ui_agent::Sessions for Gone {
    fn command(&self, _session: SessionId, _command: Command) -> Option<Reply> {
        None
    }

    fn with_local_driver(&self, _session: SessionId, _f: &mut dyn FnMut(&mut Driver)) -> bool {
        false
    }

    fn start(&self, _launch: Launch) -> Result<SessionId, LaunchError> {
        started(None)
    }

    fn end(&self, _session: SessionId) {}
}

#[cfg(test)]
mod tests {
    use ide_wire::FACTORY_SESSIONS;

    use super::*;

    #[test]
    fn a_prompt_into_an_order_whose_answer_was_lost_waits_for_its_server_instead_of_going_back() {
        let back = Back::unbound();
        let sessions = FactorySessions {
            served: Served::unbound(back.clone().into()),
            back,
            slot: Some(0),
        };
        let sessions: &dyn ide_ui_agent::Sessions = &sessions;
        let session = session_of(0, FACTORY_SESSIONS + 3);
        assert!(
            sessions.runs_once(session),
            "its connection is away, and its id stays good"
        );
        assert_eq!(sessions.asks_within(session), ide_ui_agent::ASK_WITHIN);
    }
}
