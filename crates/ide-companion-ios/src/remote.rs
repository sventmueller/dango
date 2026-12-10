//! Asking a Mac for something and waiting for its answer (E248, E249): [`fetch`] has it write a detail, [`act`] has it
//! carry out a command; both wait for the Mac's receipt and hand the outcome to the main thread. The demo answers
//! from its own data.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use ide_cloud::{Cloud, Value};
use ide_companion::{
    Action, DETAIL_ASSET, DETAIL_FIELD, Demo, Detail, Kind, Outcome, RECEIPT_FIELD, Receipt, Source, Want,
    detail_record, from_json, mac_prefix, receipt_record,
};
use objc2::MainThreadMarker;
use splat_i18n::{t, tf};

use crate::app::with_cloud;
use crate::link;
use crate::look::guarded;

/// How often the receipt is looked for.
const POLL: Duration = Duration::from_millis(250);
/// How long the Mac has to answer before the screen says it does not.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long a Mac on which Dango does not answer has, since it may just have started.
const GIVE_UP: Duration = Duration::from_secs(4);
/// How long the demo takes to answer, so its screens show their waiting state for a moment.
const DEMO_DELAY: Duration = Duration::from_millis(400);

/// A callback for the main thread that need not be `Send`.
type Done<T> = Box<dyn FnOnce(MainThreadMarker, Result<T, String>)>;

/// Asks the Mac for `want`; `done` runs on the main thread with the detail or why there is none.
pub(crate) fn fetch(
    mtm: MainThreadMarker,
    want: Want,
    demo: bool,
    done: impl FnOnce(MainThreadMarker, Result<Detail, String>) + 'static,
) {
    let done: Done<Detail> = Box::new(done);
    if demo {
        let detail = Demo.detail(&want).ok_or_else(|| t("Nichts zu zeigen.").to_owned());
        return after(mtm, DEMO_DELAY, move |mtm| done(mtm, detail));
    }
    send(mtm, Action::Fetch(want), true, move |mtm, answered| {
        done(mtm, answered.and_then(readable))
    });
}

/// Has the Mac carry out `action`; `done` runs on the main thread once the Mac did or refused it.
pub(crate) fn act(
    mtm: MainThreadMarker,
    action: Action,
    demo: bool,
    done: impl FnOnce(MainThreadMarker, Result<(), String>) + 'static,
) {
    if demo {
        return after(mtm, DEMO_DELAY, move |mtm| done(mtm, Ok(())));
    }
    send(mtm, action, false, move |mtm, answered| done(mtm, answered.map(|_| ())));
}

/// Has the Mac carry out `action`, which it answers with a detail, as a new terminal; `done` runs on the main thread
/// with the detail or why there is none.
pub(crate) fn ask(
    mtm: MainThreadMarker,
    action: Action,
    demo: bool,
    done: impl FnOnce(MainThreadMarker, Result<Detail, String>) + 'static,
) {
    let done: Done<Detail> = Box::new(done);
    if demo {
        let detail = demo_answer(&action).ok_or_else(|| t("Nichts zu zeigen.").to_owned());
        return after(mtm, DEMO_DELAY, move |mtm| done(mtm, detail));
    }
    send(mtm, action, true, move |mtm, answered| {
        done(mtm, answered.and_then(readable))
    });
}

/// The demo's answer to `action`: a new terminal is the first of its workspace's.
fn demo_answer(action: &Action) -> Option<Detail> {
    let Action::NewTerminal { workspace, .. } = action else {
        return None;
    };
    let session = Demo
        .sessions(workspace)
        .into_iter()
        .find(|session| session.kind == Kind::Terminal)?;
    match Demo.detail(&Want::Terminal {
        session: session.id.clone(),
    })? {
        Detail::Text(mut tail) => {
            tail.session = Some(session.id);
            Some(Detail::Text(tail))
        }
        _ => None,
    }
}

/// The detail of an answer that was to carry one, or why it cannot be read.
fn readable(detail: Option<Detail>) -> Result<Detail, String> {
    detail.ok_or_else(|| t("Die Antwort des Macs ließ sich nicht lesen.").to_owned())
}

/// Sends `action` and waits for its receipt, and for the detail with it when `detail` is set; `done` gets the detail
/// once the Mac carried the command out.
fn send(
    mtm: MainThreadMarker,
    action: Action,
    detail: bool,
    done: impl FnOnce(MainThreadMarker, Result<Option<Detail>, String>) + 'static,
) {
    let done: Done<Option<Detail>> = Box::new(done);
    let back = MainThreadBound::new(done, mtm);
    let here = crate::app::device(mtm);
    let prefix = mac_prefix(action.target()).to_owned();
    let mut sent = false;
    with_cloud(mtm, |cloud| {
        sent = true;
        link::send(cloud, here, action, Vec::new(), move |stored| {
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let done = back.into_inner(mtm);
                match stored {
                    Ok(id) => wait(mtm, id, detail, (prefix, Instant::now()), done),
                    Err(why) => {
                        eprintln!("companion: command not stored: {why}");
                        guarded((), || {
                            done(mtm, Err(t("iCloud hat den Befehl nicht angenommen.").to_owned()))
                        });
                    }
                }
            });
        });
    });
    if !sent {
        eprintln!("companion: no iCloud yet");
    }
}

/// A command's wait for its receipt.
struct Waiting {
    id: String,
    /// Whether a detail comes with the receipt.
    detail: bool,
    /// The prefix of the Mac it went to and when.
    sent: (String, Instant),
    /// A read of the receipt is under way.
    reading: Cell<bool>,
    /// What gets the answer; `None` once it got it.
    done: RefCell<Option<Done<Option<Detail>>>>,
}

/// Looks for command `id`'s receipt, and its detail when `detail` is set, every [`POLL`] since `sent` to the Mac of
/// `prefix`, for [`PATIENCE`] or [`GIVE_UP`] when Dango does not answer there (E261). The looks run on a clock of
/// their own; one that finds the last read still under way is skipped.
fn wait(mtm: MainThreadMarker, id: String, detail: bool, sent: (String, Instant), done: Done<Option<Detail>>) {
    let waiting = Rc::new(Waiting {
        id,
        detail,
        sent,
        reading: Cell::new(false),
        done: RefCell::new(Some(done)),
    });
    tick(mtm, waiting);
}

fn tick(mtm: MainThreadMarker, waiting: Rc<Waiting>) {
    if waiting.done.borrow().is_none() {
        return;
    }
    if !waiting.reading.replace(true) {
        read(mtm, Rc::clone(&waiting));
    }
    after(mtm, POLL, move |mtm| tick(mtm, waiting));
}

fn read(mtm: MainThreadMarker, waiting: Rc<Waiting>) {
    let (id, detail) = (waiting.id.clone(), waiting.detail);
    let back = MainThreadBound::new(Rc::clone(&waiting), mtm);
    let mut asked = false;
    with_cloud(mtm, |cloud| {
        asked = true;
        answer(cloud, &id, detail, move |found| {
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let waiting = back.into_inner(mtm);
                waiting.reading.set(false);
                settle(mtm, &waiting, found);
            });
        });
    });
    if !asked {
        waiting.reading.set(false);
    }
}

/// Hands the answer `found` to the wait, once there is one or no more patience.
fn settle(mtm: MainThreadMarker, waiting: &Waiting, found: Result<Option<(Outcome, Option<Detail>)>, String>) {
    let answer = match found {
        Ok(Some((Outcome::Done, detail))) => Ok(detail),
        Ok(Some((Outcome::Refused(why), _))) => Err(why),
        // The Mac may well have answered: iCloud failed to hand its answer to this iPhone.
        Err(why) if waiting.sent.1.elapsed() >= PATIENCE => {
            Err(tf("iCloud gibt die Antwort des Macs nicht heraus: {}", &[&why]))
        }
        Ok(None) if gone(mtm, &waiting.sent) => {
            Err(t("Der Mac antwortet nicht. Ist er wach und Dango geöffnet?").to_owned())
        }
        Err(_) | Ok(None) => return,
    };
    let done = waiting.done.borrow_mut().take();
    if let Some(done) = done {
        guarded((), || done(mtm, answer));
    }
}

/// Whether to stop waiting for an answer of the Mac of `prefix` to a command sent at `at`.
fn gone(mtm: MainThreadMarker, (prefix, at): &(String, Instant)) -> bool {
    let waited = at.elapsed();
    waited >= PATIENCE
        || (waited >= GIVE_UP && crate::reach::reachable(mtm, prefix).is_some_and(|(answers, _)| !answers))
}

/// Reads command `id`'s receipt, and its detail when `detail` is set, in one request; `None` until the receipt is
/// there. The Mac writes both in one request, so a receipt without the detail asked for means it could not be read.
fn answer(
    cloud: &Cloud,
    id: &str,
    detail: bool,
    done: impl FnOnce(Result<Option<(Outcome, Option<Detail>)>, String>) + Send + 'static,
) {
    let mut names = vec![receipt_record(id)];
    if detail {
        names.push(detail_record(id));
    }
    cloud.fetch_all(&names, &[RECEIPT_FIELD, DETAIL_FIELD, DETAIL_ASSET], move |found| {
        let fields = match found {
            Ok(fields) => fields,
            Err(why) => {
                eprintln!("companion: answer not read: {why}");
                return done(Err(why));
            }
        };
        let (mut receipt, mut detail, mut asset) = (None::<Receipt>, None, None);
        for (key, value) in fields.into_iter().flat_map(|(_, fields)| fields) {
            match value {
                Value::Text(json) if key == RECEIPT_FIELD => receipt = from_json(&json),
                Value::Text(json) if key == DETAIL_FIELD => detail = from_json::<Detail>(&json),
                Value::Asset(path) if key == DETAIL_ASSET => asset = Some(path),
                _ => {}
            }
        }
        done(Ok(receipt.map(|receipt| (receipt.outcome, with_asset(detail, asset)))));
    });
}

/// A preview's asset is the file itself (E264), every other detail's asset its JSON too large to go inline.
fn with_asset(detail: Option<Detail>, asset: Option<PathBuf>) -> Option<Detail> {
    match (detail, asset) {
        (Some(Detail::Preview(mut preview)), asset) => {
            preview.local = asset;
            Some(Detail::Preview(preview))
        }
        (detail, None) => detail,
        (_, Some(path)) => ide_cloud::take_asset(&path)
            .ok()
            .and_then(|bytes| from_json(&String::from_utf8_lossy(&bytes))),
    }
}

/// Runs `f` on the main thread after `delay`.
pub(crate) fn after(mtm: MainThreadMarker, delay: Duration, f: impl FnOnce(MainThreadMarker) + 'static) {
    let f = MainThreadBound::new(f, mtm);
    let when = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        if let Some(mtm) = MainThreadMarker::new() {
            let f = f.into_inner(mtm);
            guarded((), || f(mtm));
        }
    });
}
