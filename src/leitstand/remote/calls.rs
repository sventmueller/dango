//! The views' calls to the factories in the servers, off the main thread (E430): in the order they were made, one lane
//! per server, so a machine that is slow to answer holds up no other (R160). Reads hand out the answer kept from the
//! last time and ask again, and the views look again once a new answer differs.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use ide_core::lane::{Serial, SerialJob, Step, Unqueued};
use ide_leitstand::WindowsHost;
use ide_leitstand::wire::Call;
use ide_server::Client;
use ide_ui_agent::Unreached;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::hosts::{self, There};
use crate::context::AppContext;

/// How many calls may wait for one server before the next is turned down (E435).
const DEPTH: usize = 256;

/// The lane of the own server's factory, beside those of the machines' slots.
const OWN: u64 = u64::MAX;

type Done = Box<dyn FnOnce(&AppContext, Result<Value, Unreached>)>;

/// The lanes, the calls that wait for their answer by number, and the answers kept for reads.
#[derive(Default)]
pub(crate) struct Calls {
    lanes: RefCell<HashMap<u64, Serial>>,
    waiting: RefCell<HashMap<u64, Done>>,
    next: Cell<u64>,
    kept: RefCell<HashMap<String, Kept>>,
}

#[derive(Default)]
struct Kept {
    answer: Option<Result<Value, Unreached>>,
    asking: bool,
}

/// What a read finds: no answer yet, the last one, or that the server gave none.
pub(crate) enum Read<T> {
    Waiting,
    Answer(T),
    Unreached,
}

impl<T> Read<T> {
    pub(crate) fn answer(self) -> Option<T> {
        match self {
            Read::Answer(answer) => Some(answer),
            Read::Waiting | Read::Unreached => None,
        }
    }
}

/// Where a call goes.
enum Route {
    Own(Arc<Client>),
    There(There),
}

impl Route {
    fn lane(&self) -> u64 {
        match self {
            Route::Own(_) => OWN,
            Route::There(there) => there.slot,
        }
    }

    fn reply(&self, call: &Call) -> Result<Value, Unreached> {
        match self {
            Route::Own(client) => super::reply_with(client, call),
            Route::There(there) => hosts::reply_there(there, call),
        }
    }
}

fn route(cx: &AppContext, call: &Call) -> Option<Route> {
    match super::root_of(call) {
        Some(root) if super::is_remote(root) => super::there(cx, root).map(Route::There),
        _ => cx.server().client().map(Route::Own),
    }
}

impl Calls {
    fn run(&self, lane: u64, job: SerialJob) -> Result<(), Unqueued> {
        let mut lanes = self.lanes.borrow_mut();
        let job = match lanes.get(&lane) {
            Some(serial) => match serial.run(job) {
                Err(Unqueued::Ended(job)) => job,
                done => return done,
            },
            None => job,
        };
        let serial = Serial::start("factory-call", DEPTH).map_err(|_| Unqueued::Full)?;
        serial.run(job)?;
        lanes.insert(lane, serial);
        Ok(())
    }

    /// Forgets the answers kept for reads, as when a server came or went.
    pub(crate) fn forget(&self) {
        self.kept.borrow_mut().clear();
    }
}

/// Makes `call` after the calls before it to the same server; `done` gets the answer on the main thread.
pub(crate) fn call_then(
    cx: &AppContext,
    call: Call,
    done: impl FnOnce(&AppContext, Result<Value, Unreached>) + 'static,
) {
    match route(cx, &call) {
        Some(route) => send(cx, route, call, Box::new(done)),
        None => done(cx, Err(Unreached::Gone)),
    }
}

/// Makes `call` to the factory `there` after the calls before it, without waiting for its answer.
pub(crate) fn tell_there(cx: &AppContext, there: There, call: Call) {
    send(cx, Route::There(there), call, Box::new(told));
}

/// Makes `call`, whose answer is nothing, after the calls before it.
pub(crate) fn tell(cx: &AppContext, call: Call) {
    call_then(cx, call, told);
}

fn told(_: &AppContext, answer: Result<Value, Unreached>) {
    if let Err(why) = answer {
        ide_core::diag::report("a call to the factory", format!("{why:?}"));
    }
}

fn send(cx: &AppContext, route: Route, call: Call, done: Done) {
    let calls = cx.leitstand_runtime().remote().calls();
    let number = calls.next.get();
    calls.next.set(number + 1);
    calls.waiting.borrow_mut().insert(number, done);
    let (back, lane) = (cx.back(), route.lane());
    let job: SerialJob = Box::new(move || {
        let answer = route.reply(&call);
        crate::util::main_soon(move || {
            back.with(|cx| answered(cx, number, answer));
        });
        Step::Done
    });
    if calls.run(lane, job).is_err() {
        answered(cx, number, Err(Unreached::Gone));
    }
}

fn answered(cx: &AppContext, number: u64, answer: Result<Value, Unreached>) {
    let done = cx
        .leitstand_runtime()
        .remote()
        .calls()
        .waiting
        .borrow_mut()
        .remove(&number);
    if let Some(done) = done {
        done(cx, answer);
    }
}

/// The answer kept for the read `call`, read as `T`, which is asked for again; the views of its folder look again
/// once the new answer differs.
pub(crate) fn read<T: DeserializeOwned>(cx: &AppContext, call: &Call) -> Read<T> {
    let Ok(key) = serde_json::to_string(call) else {
        return Read::Unreached;
    };
    let (answer, ask) = {
        let mut kept = cx.leitstand_runtime().remote().calls().kept.borrow_mut();
        let entry = kept.entry(key.clone()).or_default();
        let ask = !entry.asking;
        entry.asking = true;
        (entry.answer.clone(), ask)
    };
    if ask {
        let root = super::root_of(call).map(std::path::Path::to_path_buf);
        call_then(cx, call.clone(), move |cx, answer| {
            keep(cx, &key, root.as_deref(), answer)
        });
    }
    match answer {
        None => Read::Waiting,
        Some(Ok(value)) => serde_json::from_value(value).map_or(Read::Unreached, Read::Answer),
        Some(Err(_)) => Read::Unreached,
    }
}

fn keep(cx: &AppContext, key: &str, root: Option<&std::path::Path>, answer: Result<Value, Unreached>) {
    let changed = {
        let mut kept = cx.leitstand_runtime().remote().calls().kept.borrow_mut();
        let entry = kept.entry(key.to_string()).or_default();
        entry.asking = false;
        let changed = entry.answer.as_ref() != Some(&answer);
        entry.answer = Some(answer);
        changed
    };
    if let Some(root) = root.filter(|_| changed) {
        cx.leitstand().changed_elsewhere(root);
        cx.refresh_activity(root);
    }
}
