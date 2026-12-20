//! The views' calls to the factories in the servers, off the main thread (E430): in the order they were made, one lane
//! per server, so a machine that is slow to answer holds up no other (R160). Reads hand out the answer kept from the
//! last time and ask again, and the views look again once a new answer differs. A call that changes an order and went
//! unanswered is asked after under its id, over whatever connection there is by then.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ide_core::lane::{Serial, SerialJob, Step, Unqueued};
use ide_leitstand::WindowsHost;
use ide_leitstand::wire::{Call, Kept};
use ide_server::Client;
use ide_ui_agent::Unreached;
use serde_json::Value;

use super::hosts::{self, There};
use super::kept::{Answers, Read};
use crate::context::AppContext;

/// How many calls may wait for one server before the next is turned down (E435).
const DEPTH: usize = 256;

/// The lane of the own server's factory, beside those of the machines' slots.
const OWN: u64 = u64::MAX;

/// How long a call under an id is asked after before it counts as unanswered.
const ASKED_AFTER: Duration = Duration::from_secs(30);
/// The pause before it is asked after again.
const PAUSE: Duration = Duration::from_millis(500);

type Done = Box<dyn FnOnce(&AppContext, Result<Value, Unreached>)>;

/// The lanes, the calls that wait for their answer by number, and the answers kept for reads.
#[derive(Default)]
pub(crate) struct Calls {
    lanes: RefCell<HashMap<u64, Serial>>,
    waiting: RefCell<HashMap<u64, Done>>,
    next: Cell<u64>,
    kept: Answers,
}

/// Where a call goes.
#[derive(Clone)]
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

    /// The same server over the connection there is now.
    fn now(&self, cx: &AppContext) -> Option<Route> {
        match self {
            Route::Own(_) => cx.server().client().map(Route::Own),
            Route::There(there) => {
                let client = cx.leitstand_runtime().remote().hosts().client(there.slot)?;
                Some(Route::There(There {
                    client,
                    ..there.clone()
                }))
            }
        }
    }

    fn reply(&self, call: &Call) -> Result<Value, Unreached> {
        match self {
            Route::Own(client) => super::reply_with(client, call),
            Route::There(there) => hosts::reply_there(there, call),
        }
    }
}

/// A call on its way, `waiting` under its number since it was made.
#[derive(Clone)]
struct Sent {
    number: u64,
    route: Route,
    call: Arc<Call>,
    since: Instant,
}

impl Sent {
    /// Whether the server may say more of it under its id than `answer` does.
    fn is_open(&self, answer: &Result<Value, Unreached>) -> bool {
        let unsettled = matches!(answer, Err(Unreached::Unanswered | Unreached::Unreachable));
        unsettled && self.call.once().is_some() && self.since.elapsed() < ASKED_AFTER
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

    /// The factory said that its orders changed, which an answer under way may not know yet.
    pub(crate) fn outdate(&self) {
        self.kept.outdate();
    }

    /// Forgets the answers kept for reads, as when a server came or went.
    pub(crate) fn forget(&self) {
        self.kept.forget();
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
    let sent = Sent {
        number,
        route,
        call: Arc::new(call),
        since: Instant::now(),
    };
    if ask(cx, sent).is_err() {
        answered(cx, number, Err(Unreached::Gone));
    }
}

/// Puts `sent` on its server's lane; an error is that the lane takes no more.
fn ask(cx: &AppContext, sent: Sent) -> Result<(), Unqueued> {
    let (back, lane) = (cx.back(), sent.route.lane());
    let job: SerialJob = Box::new(move || {
        let answer = sent.route.reply(&sent.call);
        crate::util::main_soon(move || {
            back.with(|cx| settle(cx, sent, answer));
        });
        Step::Done
    });
    cx.leitstand_runtime().remote().calls().run(lane, job)
}

/// Hands on the `answer` to `sent`, or asks again in a while where that may tell more.
fn settle(cx: &AppContext, sent: Sent, answer: Result<Value, Unreached>) {
    if !sent.is_open(&answer) {
        return answered(cx, sent.number, answer);
    }
    let back = cx.back();
    ide_core::main_thread::main_after(PAUSE, move || {
        back.with(|cx| {
            let again = sent.route.now(cx).map(|route| Sent { route, ..sent.clone() });
            if again.is_none_or(|again| ask(cx, again).is_err()) {
                settle(cx, sent, answer);
            }
        });
    });
}

fn answered(cx: &AppContext, number: u64, answer: Result<Value, Unreached>) {
    let calls = cx.leitstand_runtime().remote().calls();
    let done = calls.waiting.borrow_mut().remove(&number);
    if let Some(done) = done {
        done(cx, answer);
    }
}

/// The answer kept for the read `call`, whose answer is a `T`, which is asked for again; the views of its folder look
/// again once the new answer says something else.
pub(crate) fn read<T: Kept>(cx: &AppContext, call: &Call) -> Read<T> {
    let Ok(key) = serde_json::to_string(call) else {
        return Read::Unreached;
    };
    let calls = cx.leitstand_runtime().remote().calls();
    let (read, ask) = calls.kept.read(&key, SystemTime::now());
    if ask {
        let asked = call.clone();
        call_then(cx, call.clone(), move |cx, answer| {
            let calls = cx.leitstand_runtime().remote().calls();
            let came = calls.kept.keep::<T>(&key, answer, SystemTime::now());
            if let Some(root) = super::root_of(&asked).filter(|_| came.news) {
                cx.leitstand().changed_elsewhere(root);
                cx.refresh_activity(root);
            }
            if came.outdated {
                let _: Read<T> = self::read(cx, &asked);
            }
        });
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_asked_after_only_where_the_server_knows_it_by_its_id() {
        let dir = ide_core::testing::Scratch::new("lr-open");
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = ide_server::Hub::new("9.9.9", |_| {});
        ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
        let client = Arc::new(Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap());
        let sent = |call| Sent {
            number: 1,
            route: Route::Own(Arc::clone(&client)),
            call: Arc::new(call),
            since: Instant::now(),
        };
        let starts = sent(Call::StartDraft {
            root: "/w".into(),
            draft: ide_leitstand::model::draft::Draft::default(),
            once: "o".into(),
        });
        for passing in [Unreached::Unanswered, Unreached::Unreachable] {
            assert!(starts.is_open(&Err(passing)));
            assert!(!sent(Call::Running).is_open(&Err(passing)), "a read is made anew");
        }
        for settled in [Unreached::Unknowable, Unreached::Gone] {
            assert!(!starts.is_open(&Err(settled)));
        }
        assert!(!starts.is_open(&Ok(Value::Null)));
    }

    type Heard = std::rc::Rc<RefCell<Vec<Result<Value, Unreached>>>>;

    fn hears(heard: &Heard) -> Done {
        let heard = std::rc::Rc::clone(heard);
        Box::new(move |_, answer| heard.borrow_mut().push(answer))
    }

    #[test]
    fn a_call_waits_for_its_answer_and_hears_it_once() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("lr-calls");
        let cx = AppContext::default();
        cx.leitstand_runtime().unbind();
        let calls = || cx.leitstand_runtime().remote().calls();
        let heard = Heard::default();
        for _ in 0..2 {
            send(&cx, Route::Own(Arc::clone(&client)), Call::Running, hears(&heard));
        }
        assert_eq!(calls().waiting.borrow().len(), 2);
        assert_eq!(calls().lanes.borrow().len(), 1, "one lane for one server");
        let sent = Sent {
            number: 0,
            route: Route::Own(client),
            call: Arc::new(Call::Running),
            since: Instant::now(),
        };
        assert!(sent.route.now(&cx).is_none(), "the app has no server of its own now");
        for _ in 0..2 {
            settle(&cx, sent.clone(), Ok(Value::Null));
        }
        assert_eq!(*heard.borrow(), [Ok(Value::Null)]);
        assert_eq!(calls().waiting.borrow().keys().copied().collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn without_a_server_a_call_is_told_so_and_a_read_asks_again_the_next_time() {
        let cx = AppContext::default();
        let heard = Heard::default();
        call_then(&cx, Call::Running, hears(&heard));
        assert_eq!(*heard.borrow(), [Err(Unreached::Gone)]);
        tell(&cx, Call::Running);
        let calls = cx.leitstand_runtime().remote().calls();
        calls.outdate();
        calls.forget();
        assert!(calls.waiting.borrow().is_empty() && calls.lanes.borrow().is_empty());
    }
}
