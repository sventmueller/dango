//! The calls about the list, which run off the main thread and answer on it by id (E97); a change waits a while for a
//! server that does not answer yet, as one that starts with the app or restarts (E384).

use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_servers::failure::{Failure, answer};
use ide_wire::{Call, Reply};

use crate::state::servers::{Answered, Asks};
use crate::window::AppContext;
use crate::window::Back;

/// How long a change waits for the server before it says the server is not reachable.
const WAIT: Duration = Duration::from_secs(10);
/// How often a change looks for the server while it waits.
const RETRY: Duration = Duration::from_millis(200);
/// How long the server may take for a call; removing a workspace ends its terminals and agents first.
const CALL: Duration = Duration::from_secs(10);

impl Asks<AppContext> {
    fn wait(&self, then: Answered<AppContext>) -> u64 {
        let id = self.next.get() + 1;
        self.next.set(id);
        self.waiting.borrow_mut().insert(id, then);
        id
    }

    fn take(&self, id: u64) -> Option<Answered<AppContext>> {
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
    ask_patiently(cx, server, call, CALL, then);
}

/// [`ask_on`] for a call the server may take `patience` for, as it waits for somebody else.
pub(crate) fn ask_patiently(
    cx: &AppContext,
    server: Option<String>,
    call: Call,
    patience: Duration,
    then: impl FnOnce(&Rc<AppContext>, Result<Reply, Failure>) + 'static,
) {
    let id = cx.server_asks().wait(Box::new(then));
    if server.is_none() {
        crate::server_link::needed(cx);
    }
    send(cx.back(), server, id, (call, patience), Instant::now() + WAIT);
}

fn send(back: Back, server: Option<String>, id: u64, (call, patience): (Call, Duration), deadline: Instant) {
    let again = back.clone();
    back.with(move |cx| {
        if server.is_none() && super::keeps_none(cx) {
            return answered(cx, id, Err(super::why_not_live(cx)));
        }
        if let Some(client) = client_of(cx, server.as_deref()) {
            return crate::server_link::off_main(move || {
                let answer = answer(client.call(call, patience));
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
        ide_core::main_thread::main_after(RETRY, move || send(again, server, id, (call, patience), deadline));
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

fn answered(cx: &Rc<AppContext>, id: u64, answer: Result<Reply, Failure>) {
    if let Some(then) = cx.server_asks().take(id) {
        then(cx, answer);
    }
}
