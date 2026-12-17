//! The registry of the factory in the server as the AI tabs reach it: the tab on an order's session and the user's
//! own Claude sessions started from it. The tabs know these sessions by the server's number above
//! [`FACTORY_SESSIONS`], so they never meet the app's own or the server's agent sessions. As with the server's agent
//! sessions, a tab reads what the app keeps of the session and every call goes off the main thread on the session's
//! lane (E430), the factory's events starting the reads.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_core::path_map::PathMap;
use ide_leitstand::wire::{Call, TabEvent};
use ide_server::{Client, SessionOutcome};
use ide_session::{
    Command, Driver, Handle, HandleCall, HandleReply, Launch, LaunchError, PathKind, Reply, SessionId, SubscriberId,
};
use ide_ui_agent::{Link, Then, Unreached};
use ide_wire::{Call as WireCall, Reply as WireReply};
use serde::de::DeserializeOwned;

use crate::context::AppContext;
use crate::leitstand::Back;
use crate::server_agents::{Served, Way};

/// How long a call of the factory's session may take.
const WAIT: Duration = Duration::from_secs(10);

/// Where the tabs' numbers of the factory's sessions begin, below `ide_wire::SERVER_SESSIONS`.
pub(crate) const FACTORY_SESSIONS: u64 = 1 << 47;

/// The factory's registry in the server, as the AI tabs reach it.
pub(crate) fn factory_sessions(back: Back) -> Rc<dyn ide_ui_agent::Sessions> {
    factory_sessions_in(back, None)
}

/// The factory's registry in the server of the remote workspaces' machine in `slot` (E305).
pub(crate) fn host_factory_sessions(back: Back, slot: u64) -> Rc<dyn ide_ui_agent::Sessions> {
    factory_sessions_in(back, Some(slot))
}

fn factory_sessions_in(back: Back, slot: Option<u64>) -> Rc<dyn ide_ui_agent::Sessions> {
    let Some(served) = back.with(|cx| Served::new(cx)) else {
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
    match super::hosts::there_of(session) {
        Some((_, id)) => id,
        None => session.get().saturating_sub(FACTORY_SESSIONS),
    }
}

/// Whether `session` is one of a factory's in a server, the own one's or a remote machine's.
pub(crate) fn is_factory(session: SessionId) -> bool {
    (FACTORY_SESSIONS..=ide_wire::SERVER_SESSIONS).contains(&session.get())
}

/// Whether `session` is one of a remote machine's factory's.
pub(crate) fn is_host_factory(session: SessionId) -> bool {
    super::hosts::there_of(session).is_some()
}

/// The way to the factory's session `session` and its number there, while its server answers.
pub(crate) fn factory_way(cx: &AppContext, session: SessionId) -> Option<(Arc<dyn Way>, u64)> {
    let slot = super::hosts::there_of(session).map(|(slot, _)| slot);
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
                map: Some(there.map),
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
    started.map(|id| SessionId::new(id + FACTORY_SESSIONS))
}

/// The way to a factory in a server, over the factory's call, the paths moved for a remote machine's.
pub(super) struct Factory {
    pub(super) client: Arc<Client>,
    pub(super) map: Option<PathMap>,
}

impl Factory {
    /// The factory's answer to `call`, read as `T`.
    fn ask<T: DeserializeOwned>(&self, call: &Call, wait: Duration) -> Result<T, Unreached> {
        let text = match &self.map {
            Some(map) => super::hosts::outgoing(call, map),
            None => serde_json::to_string(call).ok(),
        }
        .ok_or(Unreached::Mismatch)?;
        match self.client.call(WireCall::Factory(text), wait) {
            Ok(WireReply::Answer(Some(answer))) => match &self.map {
                Some(map) => super::hosts::incoming(&answer, map).ok_or(Unreached::Mismatch),
                None => serde_json::from_str(&answer).map_err(|_| Unreached::Mismatch),
            },
            reply => Err(super::unreached(reply)),
        }
    }

    /// Tells the factory `call`, whose answer is nothing.
    fn tell(&self, call: &Call) {
        let _ = self.ask::<serde_json::Value>(call, WAIT);
    }
}

impl Way for Factory {
    fn plain(&self, id: u64, command: &Command, wait: Duration) -> Result<Reply, Unreached> {
        self.ask::<Option<Reply>>(&Call::Session(id, command.clone()), wait)?
            .ok_or(Unreached::Gone)
    }

    fn once(&self, _id: u64, _once: &str, _command: &Command, _wait: Duration) -> Option<SessionOutcome<Reply>> {
        None
    }

    fn keeps_ids(&self) -> bool {
        false
    }

    fn handle(&self, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply> {
        self.ask::<Option<HandleReply>>(&Call::Handle(id, call.clone()), wait)
            .ok()
            .flatten()
    }

    fn running(&self, _resume: &str, _wait: Duration) -> Option<u64> {
        None
    }

    fn end(&self, id: u64, _wait: Duration) {
        self.tell(&Call::EndUserSession(id));
    }
}

impl FactorySessions {
    /// The tabs' session of the factory's session `id`.
    fn session_of(&self, id: u64) -> SessionId {
        match self.slot {
            Some(slot) => super::hosts::session_of(slot, id),
            None => SessionId::new(id + FACTORY_SESSIONS),
        }
    }

    /// Tells the factory `event` of `session` after the calls before it.
    fn tell_tab(&self, session: SessionId, event: TabEvent) {
        let factory = self.back.with(|cx| factory_of(cx, self.slot)).flatten();
        if let Some(factory) = factory {
            let id = there(session);
            self.served
                .on_lane(session, move || factory.tell(&Call::Tab(id, event)));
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
        crate::server_link::off_main(move || {
            let answer = factory
                .ask::<Option<Result<u64, LaunchError>>>(&Call::StartUserSession(Box::new(portable)), WAIT)
                .ok()
                .flatten();
            let opened = match &answer {
                Some(Ok(id)) => Some(opened_in(&factory, *id)),
                _ => None,
            };
            then((answer, opened));
        });
    }

    fn end(&self, session: SessionId) {
        let way = self.back.with(|cx| factory_way(cx, session)).flatten();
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
        self.tell_tab(session, TabEvent::Answered(request.to_string()));
    }
}

/// A start in the factory as a worker found it: the factory's answer and the feed opened on the session it started.
type Begun = (
    Option<Result<u64, LaunchError>>,
    Option<Result<(crate::server_agents::Opened, PathKind, crate::server_agents::Learned), Unreached>>,
);

/// A feed opened on the factory's session `id`, with what the agent offers and the session's flags.
fn opened_in(
    factory: &Factory,
    id: u64,
) -> Result<(crate::server_agents::Opened, PathKind, crate::server_agents::Learned), Unreached> {
    let feed = format!("feed-{}", ide_thread::ThreadId::new());
    let (opened, kind) = crate::server_agents::open(factory, id, &feed)?;
    let learned = crate::server_agents::learn(factory, id);
    Ok((opened, kind, learned))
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
