//! The views' calls to the factories in the servers, off the main thread (E430): in the order they were made, one lane
//! per server, so a machine that is slow to answer holds up no other (R160). Reads hand out the answer kept from the
//! last time and ask again, and the views look again once a new answer differs. A call that changes an order and went
//! unanswered is asked after under its id, over whatever connection there is by then. Changes to drafts go out again until
//! the server confirmed them.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ide_agent_host::reach::Unreached;
use ide_core::lane::{Serial, SerialJob, Step, Unqueued};
use ide_leitstand::model::draft::Draft;
use ide_leitstand::wire::{Call, Kept};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::host::{Calls, Done, Host, Route};
use crate::kept::Read;
use crate::unsaved::Change;

/// How many calls may wait for one server before the next is turned down.
const DEPTH: usize = 256;

/// How long a call under an id is asked after before it counts as unanswered.
const ASKED_AFTER: Duration = Duration::from_secs(30);
/// The pause before a call is asked after or made again.
pub(crate) const PAUSE: Duration = Duration::from_millis(500);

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
        let serial = Serial::start("factory-call", DEPTH).map_err(|error| {
            ide_core::diag::report("starting a lane for the calls to a factory", error);
            Unqueued::Full
        })?;
        serial.run(job)?;
        lanes.insert(lane, serial);
        Ok(())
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
        None => done(cx, Err(Unreached::Unreachable)),
    }
}

/// Makes `call`, whose answer is nothing, to the server `route` leads to after the calls before it.
pub fn tell_on(cx: &dyn Host, route: Route, call: Call) {
    let told = told(call.name());
    send(cx, route, call, Box::new(told));
}

/// Makes `call`, whose answer is nothing, to the server of `root` after the calls before it; answers under way to reads
/// are from before it, so those are asked for again.
pub(crate) fn tell(cx: &dyn Host, root: &Path, call: Call) {
    cx.factory_calls().outdate();
    let told = told(call.name());
    call_then(cx, root, call, told);
}

/// Reports the call `name` as failed where no answer came to it.
fn told(name: String) -> impl FnOnce(&dyn Host, Result<Value, Unreached>) {
    move |_, answer| {
        if let Err(why) = answer {
            unanswered(&name, why);
        }
    }
}

/// Reports that the call `name` got no answer in time; any other reason was reported where it came up, with its words.
pub fn unanswered(name: &str, why: Unreached) {
    if matches!(why, Unreached::Unanswered | Unreached::Unreachable) {
        ide_core::diag::report(
            &format!("the call {name} to the factory"),
            format!("no answer: {why:?}"),
        );
    }
}

/// The `answer` to the call `name` as a `T`; one that is none is reported.
pub(crate) fn readable<T: DeserializeOwned>(name: &str, answer: Value) -> Option<T> {
    match serde_json::from_value(answer) {
        Ok(answer) => Some(answer),
        Err(error) => {
            ide_core::diag::report(&format!("reading the factory's answer to {name}"), error);
            None
        }
    }
}

/// What the answer kept for `call` goes by.
fn key(call: &Call) -> Option<String> {
    match serde_json::to_string(call) {
        Ok(key) => Some(key),
        Err(error) => {
            ide_core::diag::report(&format!("writing the call {} to the factory", call.name()), error);
            None
        }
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
    let name = sent.call.name();
    if ask(cx, sent).is_err() {
        ide_core::diag::report(&format!("the call {name} to the factory"), "its lane takes no more");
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
    if let Some(key) = key(call) {
        cx.factory_calls().kept.amend(&key, change);
    }
}

/// The answer kept for the read `call`, without asking for it again.
pub(crate) fn known<T: Kept>(cx: &dyn Host, call: &Call) -> Option<T> {
    cx.factory_calls().kept.known(&key(call)?)
}

/// The answer kept for the read `call` about `root`, whose answer is a `T`, which is asked for again; the views of the
/// folder look again once the new answer says something else.
pub(crate) fn read<T: Kept>(cx: &dyn Host, root: &Path, call: &Call) -> Read<T> {
    let Some(key) = key(call) else {
        return Read::Unreached;
    };
    let (read, ask) = cx.factory_calls().kept.read(&key, SystemTime::now());
    if ask {
        let (asked, folder) = (call.clone(), root.to_path_buf());
        call_then(cx, root, call.clone(), move |cx, answer| {
            // The folder's views say that its server cannot be reached, so that alone is no report.
            let answer = answer.ok().and_then(|value| readable::<T>(&asked.name(), value));
            let came = cx.factory_calls().kept.keep(&key, answer, SystemTime::now());
            if came.news {
                cx.leitstand().changed_elsewhere(&folder);
                cx.refresh_activity(&folder);
            }
            if matches!(asked, Call::Drafts(_)) {
                push(cx, &folder);
            }
            if came.outdated {
                let _: Read<T> = self::read(cx, &folder, &asked);
            }
        });
    }
    read
}

/// Makes `change` to draft `id` of `root`, at once for the app's views and as soon as its server takes it there.
pub(crate) fn change(cx: &dyn Host, root: &Path, id: &str, change: Change) {
    amend(
        cx,
        &Call::Drafts(root.to_path_buf()),
        |known: &mut Option<Vec<Draft>>| {
            if let Some(drafts) = known {
                change.make(id, drafts);
            }
        },
    );
    let calls = cx.factory_calls();
    calls.unsaved.put(root, id, change);
    if known::<Option<Vec<Draft>>>(cx, &Call::Drafts(root.to_path_buf())).is_some() {
        push(cx, root);
    } else if cx.factory_route(root).is_some() {
        // Its answer sends the change.
        let _: Read<Option<Vec<Draft>>> = read(cx, root, &Call::Drafts(root.to_path_buf()));
    }
}

/// Sends the server of `root` the changes to its drafts it lacks, once it says which it has: before that it may not have
/// loaded the folder and would drop them.
pub(crate) fn push(cx: &dyn Host, root: &Path) {
    let read = Call::Drafts(root.to_path_buf());
    let loaded = known::<Option<Vec<Draft>>>(cx, &read).flatten().is_some();
    if !loaded || cx.factory_route(root).is_none() {
        return;
    }
    for (id, number, change) in cx.factory_calls().unsaved.take(root) {
        cx.factory_calls().outdate();
        amend(cx, &read, |known: &mut Option<Vec<Draft>>| {
            if let Some(drafts) = known {
                change.make(&id.1, drafts);
            }
        });
        let call = change.call(id.clone());
        let name = call.name();
        call_then(cx, root, call, move |cx, answer| {
            if let Err(why) = answer {
                unanswered(&name, why);
            }
            if cx.factory_calls().unsaved.answered(&id, number, answer.map(drop)) {
                let back = cx.factory_back();
                ide_core::main_thread::main_after(PAUSE, move || {
                    back.with(|cx| push(cx, &id.0));
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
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
        assert!(kept.keep("has", Some(true), now).outdated);
        assert!(kept.read::<bool>("has", now).1);
        assert!(!kept.keep("has", Some(true), now).outdated);
    }

    #[test]
    fn without_a_server_a_call_is_told_so_and_a_read_asks_again_the_next_time() {
        let cx = TestHost::default();
        let root = Path::new("/w");
        let heard = Heard::default();
        call_then(&cx, root, Call::Running, hears(&heard));
        assert_eq!(*heard.borrow(), [Err(Unreached::Unreachable)]);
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
