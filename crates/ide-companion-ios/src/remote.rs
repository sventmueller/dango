//! Asking a Mac for something and waiting for its answer (E248, E249): [`fetch`] has it write a detail, [`act`] has it
//! carry out a command; both wait for the Mac's receipt and hand the outcome to the main thread. The demo answers
//! from its own data.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use ide_cloud::{Cloud, CloudError, Value};
use ide_companion::{
    Action, Command, DETAIL_ASSET, DETAIL_FIELD, Demo, Detail, Kind, Outcome, RECEIPT_FIELD, Receipt, Source, Want,
    detail_record, from_json, mac_prefix, receipt_record,
};
use objc2::rc::Weak;
use objc2::{MainThreadMarker, Message};
use objc2_foundation::{NSDictionary, NSFileManager, NSFileProtectionComplete, NSFileProtectionKey, NSString};
use splat_i18n::{t, tf};

use crate::app::with_cloud;
use crate::appearance::guarded;
use crate::link;

/// How long the looks for the receipt wait, one after another; the last repeats.
const POLLS: [Duration; 3] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
];
/// How long the Mac has to answer before the screen says it does not.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long a Mac on which Dango does not answer has, since it may just have started.
const GIVE_UP: Duration = Duration::from_secs(4);
/// How long the demo takes to answer, so its screens show their waiting state for a moment.
const DEMO_DELAY: Duration = Duration::from_millis(400);

/// A callback for the main thread that need not be `Send`.
pub(crate) type Done<T> = Box<dyn FnOnce(MainThreadMarker, Result<T, String>)>;

/// Why a command was not carried out, as the deliverer of `ide_companion` reads it.
pub(crate) use ide_companion::deliver::Failure;

/// [`Done`] that tells a refusal from a command that got lost.
type Reply<T> = Box<dyn FnOnce(MainThreadMarker, Result<T, Failure>)>;

/// `done` for a [`Reply`].
fn reasoned<T: 'static>(done: Done<T>) -> Reply<T> {
    Box::new(move |mtm, answered| done(mtm, answered.map_err(Failure::into_reason)))
}

/// Whether whoever waits for an answer still does; the looks for it stop once it says no.
pub(crate) type Alive = Box<dyn Fn() -> bool>;

/// Waits for as long as `owner`, typically the screen that asks, exists.
pub(crate) fn watch<C: Message + 'static>(owner: &C) -> Alive {
    let owner = Weak::from(owner);
    Box::new(move || owner.load().is_some())
}

fn always() -> Alive {
    Box::new(|| true)
}

/// Asks the Mac for `want`; `done` runs on the main thread with the detail or why there is none.
pub(crate) fn fetch(
    mtm: MainThreadMarker,
    want: Want,
    demo: bool,
    done: impl FnOnce(MainThreadMarker, Result<Detail, String>) + 'static,
) {
    fetch_while(mtm, want, demo, always(), done);
}

/// [`fetch`] for as long as `alive` says.
pub(crate) fn fetch_while(
    mtm: MainThreadMarker,
    want: Want,
    demo: bool,
    alive: Alive,
    done: impl FnOnce(MainThreadMarker, Result<Detail, String>) + 'static,
) {
    let done: Done<Detail> = Box::new(done);
    if demo {
        let detail = Demo.detail(&want).ok_or_else(|| t("Nichts zu zeigen.").to_owned());
        return after(mtm, DEMO_DELAY, move |mtm| done(mtm, detail));
    }
    send(mtm, Action::Fetch(want), (true, alive), move |mtm, answered| {
        done(mtm, answered.map_err(Failure::into_reason).and_then(readable))
    });
}

/// Has the Mac carry out `action`; `done` runs on the main thread once the Mac did or refused it.
pub(crate) fn act(
    mtm: MainThreadMarker,
    action: Action,
    demo: bool,
    done: impl FnOnce(MainThreadMarker, Result<(), String>) + 'static,
) {
    act_while(mtm, action, demo, always(), done);
}

/// [`act`] for as long as `alive` says.
pub(crate) fn act_while(
    mtm: MainThreadMarker,
    action: Action,
    demo: bool,
    alive: Alive,
    done: impl FnOnce(MainThreadMarker, Result<(), String>) + 'static,
) {
    if demo {
        return after(mtm, DEMO_DELAY, move |mtm| done(mtm, Ok(())));
    }
    send(mtm, action, (false, alive), move |mtm, answered| {
        done(mtm, answered.map(|_| ()).map_err(Failure::into_reason))
    });
}

/// Has the Mac carry out `action`, which it answers with a detail, as a new terminal; `done` runs on the main thread
/// with the detail or why there is none.
pub(crate) fn ask(
    mtm: MainThreadMarker,
    action: Action,
    demo: bool,
    done: impl FnOnce(MainThreadMarker, Result<Detail, String>) + 'static,
) {
    ask_while(mtm, action, demo, always(), done);
}

/// [`ask`] for as long as `alive` says.
pub(crate) fn ask_while(
    mtm: MainThreadMarker,
    action: Action,
    demo: bool,
    alive: Alive,
    done: impl FnOnce(MainThreadMarker, Result<Detail, String>) + 'static,
) {
    let done: Done<Detail> = Box::new(done);
    if demo {
        let detail = demo_answer(&action).ok_or_else(|| t("Nichts zu zeigen.").to_owned());
        return after(mtm, DEMO_DELAY, move |mtm| done(mtm, detail));
    }
    send(mtm, action, (true, alive), move |mtm, answered| {
        done(mtm, answered.map_err(Failure::into_reason).and_then(readable))
    });
}

/// Has the server carry out `action`, which it answers with a detail only at times, as a removal that names what still
/// runs; `done` runs on the main thread with that detail, if any, or why it was not carried out.
pub(crate) fn request_while(
    mtm: MainThreadMarker,
    action: Action,
    demo: bool,
    alive: Alive,
    done: Done<Option<Detail>>,
) {
    if demo {
        return after(mtm, DEMO_DELAY, move |mtm| done(mtm, Ok(None)));
    }
    send(mtm, action, (true, alive), reasoned(done));
}

/// Has the Mac carry out `command` as it is, with the files of `assets` in the fields their images name, so a prompt
/// sent again keeps its id (E408, E410); `done` runs on the main thread once the Mac did or refused it.
pub(crate) fn deliver(
    mtm: MainThreadMarker,
    command: Command,
    assets: Vec<(String, PathBuf)>,
    done: impl FnOnce(MainThreadMarker, Result<(), Failure>) + 'static,
) {
    let done: Reply<Option<Detail>> = Box::new(move |mtm, answered| done(mtm, answered.map(|_| ())));
    send_command(mtm, command, assets, (false, always()), done);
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

/// Sends `action` and waits for its receipt, and for the detail with it when `detail` is set, while `alive` says;
/// `done` gets the detail once the Mac carried the command out.
fn send(
    mtm: MainThreadMarker,
    action: Action,
    (detail, alive): (bool, Alive),
    done: impl FnOnce(MainThreadMarker, Result<Option<Detail>, Failure>) + 'static,
) {
    send_command(mtm, link::command(action), Vec::new(), (detail, alive), Box::new(done));
}

/// [`send`] of `command` with the files of `assets`; directly first where its server answers or no other way leads to
/// it, and over iCloud under the same id where it does not.
fn send_command(
    mtm: MainThreadMarker,
    command: Command,
    assets: Vec<(String, PathBuf)>,
    (detail, alive): (bool, Alive),
    done: Reply<Option<Detail>>,
) {
    if let Some(why) = crate::direct::only_listed(command.action.target()) {
        return guarded((), || done(mtm, Err(Failure::Refused(why.to_owned()))));
    }
    let prefix = mac_prefix(command.action.target());
    if let Some(server) = crate::direct::route(prefix).or_else(|| crate::direct::direct_only(prefix)) {
        return send_direct(mtm, server, (command, assets), (detail, alive), done);
    }
    send_icloud(mtm, (command, assets), (detail, alive), done);
}

/// Whether a prompt that waited may go to `target` now: directly, or over iCloud where a Mac reads it there and the
/// account is the one the prompt was written for.
pub(crate) fn has_way(mtm: MainThreadMarker, target: &str) -> bool {
    let prefix = mac_prefix(target);
    crate::direct::only_listed(target).is_some()
        || crate::direct::route(prefix).is_some()
        || crate::direct::direct_only(prefix).is_some()
        || icloud_takes(mtm, prefix)
}

fn icloud_takes(mtm: MainThreadMarker, prefix: &str) -> bool {
    crate::icloud_account::is_known(mtm) && crate::direct::icloud_leads_to(prefix)
}

/// Writes `command` with the files of `assets` to iCloud, where [`link::store`] lets it, and waits for its receipt; one
/// from the outbox only under the account it was written for.
fn send_icloud(
    mtm: MainThreadMarker,
    (command, assets): (Command, Vec<(String, PathBuf)>),
    (detail, alive): (bool, Alive),
    done: Reply<Option<Detail>>,
) {
    let prefix = mac_prefix(command.action.target()).to_owned();
    if crate::outbox::send::get(mtm, &command.id).is_some() && !icloud_takes(mtm, &prefix) {
        let words = crate::direct::why_silent(&prefix).to_owned();
        return guarded((), || done(mtm, Err(Failure::Lost(words))));
    }
    let here = crate::app::sender(mtm);
    let mut unsent = Some((done, alive));
    with_cloud(mtm, |cloud| {
        let Some(waits) = unsent.take() else { return };
        let back = MainThreadBound::new(waits, mtm);
        link::store(cloud, here, command, assets, move |stored| {
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let (done, alive) = back.into_inner(mtm);
                match stored {
                    Ok(id) => {
                        crate::diag::note(&id, "stored-icloud");
                        wait(mtm, id, (detail, alive), (prefix, Instant::now()), done);
                    }
                    // `link::store` names iCloud's reason in the user's words (E422).
                    Err(why) => guarded((), || done(mtm, Err(Failure::Lost(why.to_string())))),
                }
            });
        });
    });
    if let Some((done, _)) = unsent {
        eprintln!("companion: no iCloud yet");
        let why = t("iCloud hat den Befehl nicht angenommen.").to_owned();
        guarded((), || done(mtm, Err(Failure::Lost(why.to_string()))));
    }
}

/// Sends `command` with the files of `assets` to `server` over the network and hands its answer to `done`; iCloud
/// takes it under the same id when the server does not answer, unless it is one iCloud does not lead to.
fn send_direct(
    mtm: MainThreadMarker,
    server: crate::direct::Server,
    (command, assets): (Command, Vec<(String, PathBuf)>),
    (detail, alive): (bool, Alive),
    done: Reply<Option<Detail>>,
) {
    let back = MainThreadBound::new((done, alive), mtm);
    crate::worker::run("companion-direct", move || {
        let answered = link::carried(&command, &assets)
            .and_then(|carried| crate::direct::command(&server, ide_product::VERSION, &carried))
            .map(|answered| with_file(answered, &command.id));
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let (done, alive) = back.into_inner(mtm);
            let answered = match answered {
                Ok(answered) => answered,
                Err(why) if crate::direct::too_old(&why) => {
                    let why = t("Der Server ist zu alt dafür.").to_owned();
                    return guarded((), || done(mtm, Err(Failure::Refused(why))));
                }
                Err(why) => {
                    if let Some(words) = crate::direct::refused_for_good(&why) {
                        return guarded((), || done(mtm, Err(Failure::Refused(words.to_owned()))));
                    }
                    let prefix = mac_prefix(command.action.target());
                    if crate::direct::direct_only(prefix).is_some() {
                        eprintln!("companion: the server did not answer, and only the direct way leads to it: {why}");
                        let words = crate::direct::why_silent(prefix).to_owned();
                        return guarded((), || done(mtm, Err(Failure::Lost(words))));
                    }
                    eprintln!("companion: the server did not answer directly, iCloud takes over: {why}");
                    return send_icloud(mtm, (command, assets), (detail, alive), done);
                }
            };
            if crate::direct::route(mac_prefix(command.action.target())).is_none() {
                link::refresh_macs();
            }
            if lacks_file(&answered) && crate::direct::icloud_leads_to(mac_prefix(command.action.target())) {
                return send_icloud(mtm, (command, assets), (detail, alive), done);
            }
            if !alive() {
                return discard(answered.detail);
            }
            let answer = match Failure::of(answered.outcome, answered.unclear) {
                None => Ok(answered.detail),
                Some(failure) => {
                    discard(answered.detail);
                    Err(failure)
                }
            };
            guarded((), || done(mtm, answer));
        });
    });
}

/// `answered` with a preview's file, which the direct way brings inline, kept as a file of its own like iCloud's
/// asset; a file that cannot be kept leaves the preview without one.
fn with_file(mut answered: ide_companion::Answered, id: &str) -> ide_companion::Answered {
    use base64::Engine;
    let Some(asset) = answered.asset.take() else {
        return answered;
    };
    let Some(Detail::Preview(preview)) = &mut answered.detail else {
        return answered;
    };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(asset) else {
        return answered;
    };
    let file = std::env::temp_dir().join(format!("received-{id}"));
    if std::fs::write(&file, bytes).is_ok() {
        protect(&file);
        preview.local = Some(file);
    }
    answered
}

/// Whether `answered` is a preview that should carry its file but has none here, as where it could not be kept.
fn lacks_file(answered: &ide_companion::Answered) -> bool {
    matches!(
        &answered.detail,
        Some(Detail::Preview(preview)) if preview.reason.is_none() && preview.local.is_none()
    )
}

/// A command's wait for its receipt.
struct Waiting {
    id: String,
    /// Whether a detail comes with the receipt.
    detail: bool,
    alive: Alive,
    /// The looks so far, which space the next.
    looks: Cell<usize>,
    /// The prefix of the Mac it went to and when.
    sent: (String, Instant),
    /// A read of the receipt is under way.
    reading: Cell<bool>,
    /// What gets the answer; `None` once it got it.
    done: RefCell<Option<Reply<Option<Detail>>>>,
}

/// Looks for command `id`'s receipt, and its detail when `detail` is set, spaced by [`POLLS`] since `sent` to the Mac
/// of `prefix`, for [`PATIENCE`] or [`GIVE_UP`] when Dango does not answer there (E261), and only while `alive` says.
/// The looks run on a clock of their own; one that finds the last read still under way is skipped.
fn wait(
    mtm: MainThreadMarker,
    id: String,
    (detail, alive): (bool, Alive),
    sent: (String, Instant),
    done: Reply<Option<Detail>>,
) {
    let waiting = Rc::new(Waiting {
        id,
        detail,
        alive,
        looks: Cell::new(0),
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
    if !(waiting.alive)() {
        waiting.done.borrow_mut().take();
        return;
    }
    if !waiting.reading.replace(true) {
        read(mtm, Rc::clone(&waiting));
    }
    let looks = waiting.looks.get();
    waiting.looks.set(looks + 1);
    let pause = POLLS[looks.min(POLLS.len() - 1)];
    after(mtm, pause, move |mtm| tick(mtm, waiting));
}

fn read(mtm: MainThreadMarker, waiting: Rc<Waiting>) {
    let (id, detail) = (waiting.id.clone(), waiting.detail);
    let back = MainThreadBound::new(Rc::clone(&waiting), mtm);
    let mut asked = false;
    with_cloud(mtm, |cloud| {
        asked = true;
        receipt(cloud, &id, detail, move |found| {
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
fn settle(mtm: MainThreadMarker, waiting: &Waiting, found: Result<Option<(Receipt, Option<Detail>)>, CloudError>) {
    let answer = match found {
        Ok(Some((receipt, detail))) => match Failure::of(receipt.outcome, receipt.unclear) {
            None => Ok(detail),
            Some(failure) => {
                discard(detail);
                Err(failure)
            }
        },
        // The Mac may well have answered: iCloud failed to hand its answer to this iPhone.
        Err(why) if waiting.sent.1.elapsed() >= PATIENCE => Err(Failure::Lost(tf(
            "iCloud gibt die Antwort des Macs nicht heraus: {}",
            &[&why.to_string()],
        ))),
        Ok(None) if gone(mtm, &waiting.sent) => Err(Failure::Lost(
            t("Der Mac antwortet nicht. Ist er wach und Dango geöffnet?").to_owned(),
        )),
        Err(_) | Ok(None) => return,
    };
    let done = waiting.done.borrow_mut().take().filter(|_| (waiting.alive)());
    match done {
        Some(done) => guarded((), || done(mtm, answer)),
        None => discard(answer.ok().flatten()),
    }
}

/// Removes the file a detail nobody takes brought along.
fn discard(detail: Option<Detail>) {
    if let Some(Detail::Preview(preview)) = detail
        && let Some(file) = preview.local
    {
        let _ = std::fs::remove_file(file);
    }
}

/// Keeps `file` encrypted while the iPhone is locked, where the device protects files.
pub(crate) fn protect(file: &Path) {
    // SAFETY: both are immutable constants Foundation exports.
    let (key, complete) = unsafe { (NSFileProtectionKey, NSFileProtectionComplete) };
    let attributes = NSDictionary::from_slices(&[key], &[complete.as_ref()]);
    let path = NSString::from_str(&file.to_string_lossy());
    // SAFETY: the dictionary maps a file attribute key to a value of the type that key takes.
    if let Err(error) = unsafe { NSFileManager::defaultManager().setAttributes_ofItemAtPath_error(&attributes, &path) }
    {
        eprintln!("companion: file not protected: {}", error.localizedDescription());
    }
}

/// Whether to stop waiting for an answer of the Mac of `prefix` to a command sent at `at`.
fn gone(mtm: MainThreadMarker, (prefix, at): &(String, Instant)) -> bool {
    let waited = at.elapsed();
    waited >= PATIENCE
        || (waited >= GIVE_UP && crate::mac_reach::reachable(mtm, prefix).is_some_and(|(answers, _)| !answers))
}

/// Reads command `id`'s receipt, and its detail when `detail` is set, in one request; `None` until the receipt is
/// there. The Mac writes both in one request, so a receipt without the detail asked for means it could not be read.
pub(crate) fn answer(
    cloud: &Cloud,
    id: &str,
    detail: bool,
    done: impl FnOnce(Result<Option<(Outcome, Option<Detail>)>, String>) + Send + 'static,
) {
    receipt(cloud, id, detail, move |found| {
        done(
            found
                .map(|found| found.map(|(receipt, detail)| (receipt.outcome, detail)))
                .map_err(|why| why.to_string()),
        );
    });
}

/// [`answer`] with the whole receipt, which says whether a refusal leaves it open if the command took effect (E412).
fn receipt(
    cloud: &Cloud,
    id: &str,
    detail: bool,
    done: impl FnOnce(Result<Option<(Receipt, Option<Detail>)>, CloudError>) + Send + 'static,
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
                value if key == RECEIPT_FIELD => receipt = value.text().and_then(from_json),
                value if key == DETAIL_FIELD => detail = value.text().and_then(from_json::<Detail>),
                Value::Asset(path) if key == DETAIL_ASSET => asset = Some(path),
                _ => {}
            }
        }
        done(Ok(receipt.map(|receipt| (receipt, with_asset(detail, asset)))));
    });
}

/// A preview's asset is the file itself (E264), every other detail's asset its JSON too large to go inline.
fn with_asset(detail: Option<Detail>, asset: Option<PathBuf>) -> Option<Detail> {
    match (detail, asset) {
        (Some(Detail::Preview(mut preview)), asset) => {
            if let Some(file) = &asset {
                protect(file);
            }
            preview.local = asset;
            Some(Detail::Preview(preview))
        }
        (detail, None) => detail,
        (_, Some(path)) => {
            let bytes = ide_cloud::take_asset(&path);
            if bytes.is_err() {
                let _ = std::fs::remove_file(&path);
            }
            bytes.ok().and_then(|bytes| from_json(&String::from_utf8_lossy(&bytes)))
        }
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
