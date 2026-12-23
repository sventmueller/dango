//! The views' calls to the factories in the servers, off the main thread (E430): in the order they were made, one lane
//! per server, so a machine that is slow to answer holds up no other (R160). Reads hand out the answer kept from the
//! last time and ask again, and the views look again once a new answer differs. A call that changes an order and went
//! unanswered is asked after under its id, over whatever connection there is by then.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ide_agent_host::reach::Unreached;
use ide_core::lane::{Serial, SerialJob, Step, Unqueued};
use ide_leitstand::wire::{Call, Kept};
use serde_json::Value;

use crate::kept::{Answers, Read};
use crate::{Host, Route};

/// How many calls may wait for one server before the next is turned down (E435).
const DEPTH: usize = 256;

/// How long a call under an id is asked after before it counts as unanswered.
const ASKED_AFTER: Duration = Duration::from_secs(30);
/// The pause before it is asked after again.
const PAUSE: Duration = Duration::from_millis(500);

type Done = Box<dyn FnOnce(&dyn Host, Result<Value, Unreached>)>;

/// The lanes, the calls that wait for their answer by number, and the answers kept for reads.
#[derive(Default)]
pub struct Calls {
    lanes: RefCell<HashMap<u64, Serial>>,
    waiting: RefCell<HashMap<u64, Done>>,
    next: Cell<u64>,
    kept: Answers,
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
    pub fn outdate(&self) {
        self.kept.outdate();
    }

    /// Forgets the answers kept for reads, as when a server came or went.
    pub fn forget(&self) {
        self.kept.forget();
    }
}

/// Makes `call` to the server of `root` after the calls before it; `done` gets the answer on the main thread.
pub(crate) fn call_then(
    cx: &dyn Host,
    root: &Path,
    call: Call,
    done: impl FnOnce(&dyn Host, Result<Value, Unreached>) + 'static,
) {
    match cx.factory_route(root) {
        Some(route) => send(cx, route, call, Box::new(done)),
        None => done(cx, Err(Unreached::Gone)),
    }
}

/// Makes `call`, whose answer is nothing, to the server `route` leads to after the calls before it.
pub fn tell_on(cx: &dyn Host, route: Route, call: Call) {
    send(cx, route, call, Box::new(told));
}

/// Makes `call`, whose answer is nothing, to the server of `root` after the calls before it; answers under way to reads
/// are from before it, so those are asked for again.
pub(crate) fn tell(cx: &dyn Host, root: &Path, call: Call) {
    cx.factory_calls().outdate();
    call_then(cx, root, call, told);
}

fn told(_: &dyn Host, answer: Result<Value, Unreached>) {
    if let Err(why) = answer {
        ide_core::diag::report("a call to the factory", format!("{why:?}"));
    }
}

fn send(cx: &dyn Host, route: Route, call: Call, done: Done) {
    let calls = cx.factory_calls();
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
fn ask(cx: &dyn Host, sent: Sent) -> Result<(), Unqueued> {
    let (back, lane) = (cx.factory_back(), sent.route.lane);
    let job: SerialJob = Box::new(move || {
        let answer = sent.route.reply(&sent.call);
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| settle(cx, sent, answer));
        });
        Step::Done
    });
    cx.factory_calls().run(lane, job)
}

/// Hands on the `answer` to `sent`, or asks again in a while where that may tell more.
fn settle(cx: &dyn Host, sent: Sent, answer: Result<Value, Unreached>) {
    if !sent.is_open(&answer) {
        return answered(cx, sent.number, answer);
    }
    let back = cx.factory_back();
    ide_core::main_thread::main_after(PAUSE, move || {
        back.with(|cx| {
            let again = cx.factory_client(sent.route.lane).map(|client| {
                let mut again = sent.clone();
                again.route.client = client;
                again
            });
            if again.is_none_or(|again| ask(cx, again).is_err()) {
                settle(cx, sent, answer);
            }
        });
    });
}

fn answered(cx: &dyn Host, number: u64, answer: Result<Value, Unreached>) {
    let calls = cx.factory_calls();
    let done = calls.waiting.borrow_mut().remove(&number);
    if let Some(done) = done {
        done(cx, answer);
    }
}

/// Lets the answer kept for the read `call` say what the app is about to tell the server.
pub(crate) fn amend<T: Kept>(cx: &dyn Host, call: &Call, change: impl FnOnce(&mut T)) {
    if let Ok(key) = serde_json::to_string(call) {
        cx.factory_calls().kept.amend(&key, change);
    }
}

/// The answer kept for the read `call` about `root`, whose answer is a `T`, which is asked for again; the views of the
/// folder look again once the new answer says something else.
pub(crate) fn read<T: Kept>(cx: &dyn Host, root: &Path, call: &Call) -> Read<T> {
    let Ok(key) = serde_json::to_string(call) else {
        return Read::Unreached;
    };
    let (read, ask) = cx.factory_calls().kept.read(&key, SystemTime::now());
    if ask {
        let (asked, folder) = (call.clone(), root.to_path_buf());
        call_then(cx, root, call.clone(), move |cx, answer| {
            let came = cx.factory_calls().kept.keep::<T>(&key, answer, SystemTime::now());
            if came.news {
                cx.leitstand().changed_elsewhere(&folder);
                cx.refresh_activity(&folder);
            }
            if came.outdated {
                let _: Read<T> = self::read(cx, &folder, &asked);
            }
        });
    }
    read
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::OWN;
    use crate::testing::{TestHost, client};

    fn own(client: &Arc<ide_server_client::Client>) -> Route {
        Route {
            client: Arc::clone(client),
            map: None,
            lane: OWN,
        }
    }

    #[test]
    fn a_call_is_asked_after_only_where_the_server_knows_it_by_its_id() {
        let (_dir, client) = client("fc-open");
        let sent = |call| Sent {
            number: 1,
            route: own(&client),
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

    type Heard = Rc<RefCell<Vec<Result<Value, Unreached>>>>;

    fn hears(heard: &Heard) -> Done {
        let heard = Rc::clone(heard);
        Box::new(move |_, answer| heard.borrow_mut().push(answer))
    }

    #[test]
    fn a_call_waits_for_its_answer_and_hears_it_once() {
        let (_dir, client) = client("fc-calls");
        let cx = TestHost::default();
        let heard = Heard::default();
        for _ in 0..2 {
            send(&cx, own(&client), Call::Running, hears(&heard));
        }
        let calls = cx.factory_calls();
        assert_eq!(calls.waiting.borrow().len(), 2);
        assert_eq!(calls.lanes.borrow().len(), 1, "one lane for one server");
        let sent = Sent {
            number: 0,
            route: own(&client),
            call: Arc::new(Call::Running),
            since: Instant::now(),
        };
        for _ in 0..2 {
            settle(&cx, sent.clone(), Ok(Value::Null));
        }
        assert_eq!(*heard.borrow(), [Ok(Value::Null)]);
        assert_eq!(calls.waiting.borrow().keys().copied().collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn a_read_under_way_when_something_is_told_is_asked_for_again() {
        let cx = TestHost::default();
        let kept = &cx.factory_calls().kept;
        let now = SystemTime::now();
        assert!(kept.read::<bool>("has", now).1);
        tell(&cx, Path::new("/w"), Call::Running);
        assert!(kept.keep::<bool>("has", Ok(Value::Bool(true)), now).outdated);
        assert!(kept.read::<bool>("has", now).1);
        assert!(!kept.keep::<bool>("has", Ok(Value::Bool(true)), now).outdated);
    }

    #[test]
    fn without_a_server_a_call_is_told_so_and_a_read_asks_again_the_next_time() {
        let cx = TestHost::default();
        let root = Path::new("/w");
        let heard = Heard::default();
        call_then(&cx, root, Call::Running, hears(&heard));
        assert_eq!(*heard.borrow(), [Err(Unreached::Gone)]);
        tell(&cx, root, Call::Running);
        assert_eq!(read::<bool>(&cx, root, &Call::Has(root.into())), Read::Waiting);
        assert_eq!(read::<bool>(&cx, root, &Call::Has(root.into())), Read::Unreached);
        let calls = cx.factory_calls();
        calls.outdate();
        calls.forget();
        assert_eq!(read::<bool>(&cx, root, &Call::Has(root.into())), Read::Waiting);
        assert!(calls.waiting.borrow().is_empty() && calls.lanes.borrow().is_empty());
    }
}
