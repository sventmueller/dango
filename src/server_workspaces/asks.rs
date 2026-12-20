//! The calls about the list, which run off the main thread and answer on it by id (E97); a change waits a while for a
//! server that does not answer yet, as one that starts with the app or restarts (E384).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_server::CallError;
use ide_wire::{Call, Refusal, Reply};
use splat_i18n::t;

use crate::context::AppContext;
use crate::leitstand::Back;

/// How long a change waits for the server before it says the server is not reachable.
const WAIT: Duration = Duration::from_secs(10);
/// How often a change looks for the server while it waits.
const RETRY: Duration = Duration::from_millis(200);
/// How long the server may take for a call; removing a workspace ends its terminals and agents first.
const CALL: Duration = Duration::from_secs(10);

type Then = Box<dyn FnOnce(&Rc<AppContext>, Result<Reply, Failure>)>;

/// The answers the app waits for, by id.
#[derive(Default)]
pub(crate) struct Asks {
    waiting: RefCell<HashMap<u64, Then>>,
    next: Cell<u64>,
}

/// Why a call about the list has no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// No server answered in time.
    Unreachable,
    /// The server said no, for this reason.
    Refused(Refusal),
}

impl Failure {
    pub(crate) fn unexpected(reply: &Reply) -> Failure {
        Failure::Refused(format!("{reply:?}").into())
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Unreachable => f.write_str(t("Der Server ist nicht erreichbar.")),
            Failure::Refused(why) => f.write_str(&why.reason),
        }
    }
}

impl Asks {
    fn wait(&self, then: Then) -> u64 {
        let id = self.next.get() + 1;
        self.next.set(id);
        self.waiting.borrow_mut().insert(id, then);
        id
    }

    fn take(&self, id: u64) -> Option<Then> {
        self.waiting.borrow_mut().remove(&id)
    }
}

/// Sends `call` to this Mac's server, waiting for it up to [`WAIT`], and runs `then` with its answer on the main
/// thread.
pub(super) fn ask(cx: &AppContext, call: Call, then: impl FnOnce(&Rc<AppContext>, Result<Reply, Failure>) + 'static) {
    ask_on(cx, None, call, then);
}

/// Sends `call` to the added server `server`, or to this Mac's without one, as [`ask`] does.
pub(crate) fn ask_on(
    cx: &AppContext,
    server: Option<String>,
    call: Call,
    then: impl FnOnce(&Rc<AppContext>, Result<Reply, Failure>) + 'static,
) {
    let id = cx.server_workspaces().asks.wait(Box::new(then));
    send(cx.back(), server, id, call, Instant::now() + WAIT);
}

/// Sends `call` if the server answers now, else lets it go.
pub(super) fn ask_now(
    cx: &AppContext,
    call: Call,
    then: impl FnOnce(&Rc<AppContext>, Result<Reply, Failure>) + 'static,
) {
    if cx.server().client().is_none() {
        return;
    }
    ask(cx, call, then);
}

fn send(back: Back, server: Option<String>, id: u64, call: Call, deadline: Instant) {
    let again = back.clone();
    back.with(move |cx| {
        if server.is_none() && super::keeps_none(cx) {
            return answered(cx, id, Err(super::why_not_live(cx)));
        }
        if let Some(client) = client_of(cx, server.as_deref()) {
            return crate::server_link::off_main(move || {
                let answer = answer(client.call(call, CALL));
                ide_core::main_thread::main_soon(move || {
                    again.with(|cx| answered(cx, id, answer));
                });
            });
        }
        if let Some(why) = no_way(cx, server.as_deref()) {
            return answered(cx, id, Err(Failure::Refused(why.into())));
        }
        if Instant::now() >= deadline {
            return answered(cx, id, Err(Failure::Unreachable));
        }
        ide_core::main_thread::main_after(RETRY, move || send(again, server, id, call, deadline));
    });
}

/// Why waiting for the server changes nothing, as it is of another version.
fn no_way(cx: &AppContext, server: Option<&str>) -> Option<String> {
    match server {
        Some(key) => cx.servers().mismatch(key),
        None => cx.server().outdated().map(|why| why.0),
    }
}

fn client_of(cx: &AppContext, server: Option<&str>) -> Option<std::sync::Arc<ide_server::Client>> {
    match server {
        Some(key) => cx.servers().client(key),
        None => cx.server().client(),
    }
}

pub(crate) fn answer(result: Result<Reply, CallError>) -> Result<Reply, Failure> {
    match result {
        Ok(Reply::Refused(why)) | Err(CallError::Refused(why)) => Err(Failure::Refused(why)),
        Ok(reply) => Ok(reply),
        Err(CallError::Closed | CallError::Expired) => Err(Failure::Unreachable),
    }
}

fn answered(cx: &Rc<AppContext>, id: u64, answer: Result<Reply, Failure>) {
    if let Some(then) = cx.server_workspaces().asks.take(id) {
        then(cx, answer);
    }
}
