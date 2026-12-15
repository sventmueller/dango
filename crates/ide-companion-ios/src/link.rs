//! The link to the Macs through the shared CloudKit container: the app reads every Mac's snapshot, subscribes to their
//! changes, and answers a Mac's pings with a pong that carries when the push arrived, so the Mac can time the way.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};

use ide_cloud::{Cloud, DatedRecord, Push, Value, record_of_push};
use ide_companion::{
    ASK_ALLOW, ASK_CATEGORY, ASK_ENTRY, ASK_TYPE, Action, COMMAND_FIELD, COMMAND_TYPE, Command, DETAIL_AT,
    DETAIL_FIELD, Detail, FIELD, GRANT_FIELD, GRANT_TYPE, HERE_PREFIX, Publication, RECORD_TYPE, SEEN_FIELD, Snapshot,
    Snapshots, THREAD_FIELD, Taken, ThreadCopy, ThreadRead, ThreadView, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE,
    from_json, live_record, tail_record, thread_record, to_json,
};
use ide_product::ICLOUD_CONTAINER;
use objc2::MainThreadMarker;
use objc2_foundation::{NSDictionary, NSNotificationCenter, NSString};
use objc2_ui_kit::UIBackgroundFetchResult;

/// The notification the screens reload on: a push, or the app coming to the front.
pub(crate) const CHANGED: &str = "IDECompanionChanged";
/// The scene came to the front, after which screens restart the polls they stopped while it was away.
pub(crate) const BECAME_ACTIVE: &str = "IDECompanionBecameActive";
/// A refresh of just the workspace list: periodic, or a push about a Mac's snapshot.
pub(crate) const REFRESH_MACS: &str = "IDECompanionRefreshMacs";
/// A push about a Mac's snapshot, whose record name is the notification's object.
pub(crate) const MAC_PUSHED: &str = "IDECompanionMacPushed";
/// A push about a thread record, whose name is the notification's object.
pub(crate) const THREAD_PUSHED: &str = "IDECompanionThreadPushed";
const PINGS: &str = "pings";
const MACS: &str = "macs";
const THREADS: &str = "threads";
const WAITS: &str = "waits";
const ASKS: &str = "asks";

/// Milliseconds since 1970, on the clock the simulator shares with its Mac.
pub(crate) fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Opens the container and makes sure the subscriptions exist: silent ones to the Macs' snapshots and pings, and
/// visible ones to the notices that an agent waits or asks for permission. Threads have none, as an open thread reads
/// itself every second (E279), so the one earlier versions made is removed.
pub(crate) fn open() -> Cloud {
    let cloud = Cloud::new(ICLOUD_CONTAINER);
    cloud.account(|account| eprintln!("companion: iCloud account {account:?}"));
    let wait = Push::Alert {
        title: WAIT_TITLE,
        body: WAIT_TEXT,
        category: None,
        keys: &[],
    };
    let ask = Push::Alert {
        title: WAIT_TITLE,
        body: WAIT_TEXT,
        category: Some(ASK_CATEGORY),
        // CloudKit carries at most three keys; the refusal's choice is read from the record when it is pressed.
        keys: &[WAIT_SESSION, ASK_ENTRY, ASK_ALLOW],
    };
    for (id, kind, push) in [
        (MACS, RECORD_TYPE, Push::Silent),
        (PINGS, "Ping", Push::Silent),
        (WAITS, WAIT_TYPE, wait),
        (ASKS, ASK_TYPE, ask),
    ] {
        cloud.subscribe(id, kind, push, move |done| {
            eprintln!("companion: subscription to {id} {done:?}");
        });
    }
    cloud.unsubscribe(THREADS, |done| {
        if let Err(why) = done {
            eprintln!("companion: subscription to {THREADS} not removed: {why}");
        }
    });
    cloud
}

/// Tells the screens to reload.
pub(crate) fn announce() {
    post(CHANGED);
}

/// Tells the screens the app came to the front.
pub(crate) fn became_active() {
    post(BECAME_ACTIVE);
}

pub(crate) fn refresh_macs() {
    post(REFRESH_MACS);
}

/// Tells the screens what push `user_info` is about, so each reads only what changed: a Mac's snapshot the list, by
/// its name, a thread record its screen; the notices and pings have their own ways, and a push of no record reloads
/// all.
pub(crate) fn pushed(user_info: &NSDictionary) {
    match record_of_push(user_info) {
        Some(record) if record.starts_with("mac-") => post_record(MAC_PUSHED, &record),
        Some(record) if record.starts_with("thread-") || record.starts_with("tail-") => {
            post_record(THREAD_PUSHED, &record);
        }
        Some(_) => {}
        None => announce(),
    }
}

fn post_record(name: &str, record: &str) {
    let record = NSString::from_str(record);
    // SAFETY: posting a named notification with a string object and without user info has no further requirements.
    unsafe {
        NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(name), Some(&record));
    }
}

fn post(name: &str) {
    // SAFETY: posting a named notification without object or user info has no further requirements.
    unsafe { NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(name), None) };
}

/// Writes that the app on device `device` is in front now, which has the Macs read its commands every few seconds:
/// macOS holds a silent push back to a few an hour, so a command's push alone often comes late.
pub(crate) fn here(cloud: &Cloud, device: &str) {
    let fields = [(SEEN_FIELD, Value::Number(now()))];
    cloud.save(COMMAND_TYPE, &format!("{HERE_PREFIX}{device}"), &fields, |done| {
        if let Err(why) = done {
            eprintln!("companion: presence not written: {why}");
        }
    });
}

/// Reads recently active instances for callers that do not keep a local copy.
pub(crate) fn snapshots(cloud: &Cloud, done: impl FnOnce(Option<Snapshots>) + Send + 'static) {
    publications(cloud, move |records| {
        done(records.map(|records| Snapshots::active(&records, now() / 1000.0, ide_product::NAME)));
    });
}

/// Reads each instance's snapshot and the time CloudKit received its last update.
pub(crate) fn publications(cloud: &Cloud, done: impl FnOnce(Option<Vec<Publication>>) + Send + 'static) {
    let hold = crate::app::push_hold();
    cloud.query_modified(RECORD_TYPE, &[FIELD], move |found| {
        let _hold = hold;
        match found {
            Ok(records) => done(Some(records.into_iter().filter_map(publication_of).collect())),
            Err(why) => {
                eprintln!("companion: snapshots not read: {why}");
                done(None);
            }
        }
    });
}

/// The servers the user's Macs handed this iPhone (E304), as the JSON of each grant; a grant counts only from the
/// encrypted field.
pub(crate) fn grants(cloud: &Cloud, done: impl FnOnce(Vec<String>) + Send + 'static) {
    cloud.query(GRANT_TYPE, &[GRANT_FIELD], move |found| match found {
        Ok(records) => done(
            (records.into_iter().flat_map(|(_, fields)| fields))
                .filter_map(|(key, value)| match value {
                    Value::Private { text, sealed: true } if key == GRANT_FIELD => Some(text),
                    _ => None,
                })
                .collect(),
        ),
        Err(why) => {
            eprintln!("companion: grants not read: {why}");
            done(Vec::new());
        }
    });
}

/// Reads the snapshot of record `record` by name, which unlike the query sees it as soon as it is saved; `done` gets
/// `Some(None)` when the record is gone and `None` when it could not be read.
pub(crate) fn publication(
    cloud: &Cloud,
    record: &str,
    done: impl FnOnce(Option<Option<Publication>>) + Send + 'static,
) {
    let hold = crate::app::push_hold();
    cloud.fetch_modified(&[record.to_owned()], &[FIELD], move |found| {
        let _hold = hold;
        match found {
            Ok(records) => done(Some(records.into_iter().find_map(publication_of))),
            Err(why) => {
                eprintln!("companion: snapshot not read: {why}");
                done(None);
            }
        }
    });
}

fn publication_of(record: DatedRecord) -> Option<Publication> {
    let modified = record.modified?;
    let snapshot = record.fields.into_iter().find_map(|(key, value)| match value {
        value if key == FIELD => Snapshot::from_json(value.text()?),
        _ => None,
    })?;
    Some(Publication {
        record: record.name,
        modified,
        snapshot,
    })
}

/// Reads the live record of terminal `session` (E269); `done` gets when the Mac wrote it, in milliseconds since 1970,
/// with the lines, or `None` when there is none or it could not be read.
pub(crate) fn live(cloud: &Cloud, session: &str, done: impl FnOnce(Option<(f64, Detail)>) + Send + 'static) {
    if let Some(server) = crate::direct::route(ide_companion::mac_prefix(session)) {
        let session = session.to_owned();
        return in_background(move || done(crate::direct::live(&server, ide_product::VERSION, &session, now())));
    }
    cloud.fetch(&live_record(session), &[DETAIL_FIELD, DETAIL_AT], move |found| {
        let fields = match found {
            Ok(fields) => fields.unwrap_or_default(),
            Err(why) => {
                eprintln!("companion: terminal not read: {why}");
                Vec::new()
            }
        };
        let (mut at, mut detail) = (None, None);
        for (key, value) in fields {
            match value {
                Value::Number(number) if key == DETAIL_AT => at = Some(number),
                value if key == DETAIL_FIELD => detail = value.text().and_then(from_json::<Detail>),
                _ => {}
            }
        }
        done(at.zip(detail));
    });
}

/// Answers the ping a push is about, if it is about one.
pub(crate) fn answer(cloud: &Cloud, user_info: &NSDictionary) {
    let received = now();
    let Some(ping) = record_of_push(user_info).filter(|name| name.starts_with("ping-")) else {
        return;
    };
    eprintln!("companion: ping {ping} arrived");
    let fields = [
        ("ping", Value::Text(ping.clone())),
        ("received", Value::Number(received)),
    ];
    let hold = crate::app::push_hold();
    cloud.save("Pong", &format!("pong-{ping}"), &fields, move |done| {
        eprintln!("companion: pong for {ping} {done:?}");
        drop(hold);
    });
}

/// Who sends a command: the iPhone's presence record, when known, and what the active Macs can.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sender {
    pub(crate) device: Option<String>,
    pub(crate) abilities: ide_companion::Abilities,
}

/// Writes `action` as a command for its Mac, with the files of `assets` in the record's fields of those names, and in
/// the same request into the presence record of device `here`, which the Macs read without the delay of a query;
/// `done` gets the command's id once CloudKit stored it.
pub(crate) fn send(
    cloud: &Cloud,
    from: Sender,
    action: Action,
    assets: Vec<(String, PathBuf)>,
    done: impl FnOnce(Result<String, String>) + Send + 'static,
) {
    let sent = now();
    let id = command_id(sent);
    let sealed = from.abilities.seals(action.target());
    let command = Command {
        id: id.clone(),
        sent,
        action,
    };
    if let Some(server) = crate::direct::route(ide_companion::mac_prefix(command.action.target())) {
        let cloud = cloud.clone();
        return in_background(move || {
            let answered = carried(&command, &assets)
                .and_then(|carried| crate::direct::command(&server, ide_product::VERSION, &carried));
            match answered {
                Ok(answered) => done(match answered.outcome {
                    ide_companion::Outcome::Done => Ok(id),
                    ide_companion::Outcome::Refused(why) => Err(why),
                }),
                Err(why) => {
                    eprintln!("companion: the server did not answer directly, iCloud takes over: {why}");
                    send_icloud(&cloud, from, command, assets, sealed, done);
                }
            }
        });
    }
    send_icloud(cloud, from, command, assets, sealed, done);
}

/// `command` with the files of `assets` in the images that name their fields, as the direct way carries them.
fn carried(command: &Command, assets: &[(String, PathBuf)]) -> std::io::Result<Command> {
    use base64::Engine;
    let mut carried = command.clone();
    if let Action::Prompt { images, .. } = &mut carried.action {
        for image in images.iter_mut() {
            if let Some((_, path)) = assets.iter().find(|(field, _)| *field == image.field) {
                let bytes = std::fs::read(path)?;
                image.data = Some(base64::engine::general_purpose::STANDARD.encode(bytes));
            }
        }
    }
    Ok(carried)
}

/// Writes `command` with `assets` as its record, and its hint into the presence record of the device `from` names.
fn send_icloud(
    cloud: &Cloud,
    from: Sender,
    command: Command,
    assets: Vec<(String, PathBuf)>,
    sealed: bool,
    done: impl FnOnce(Result<String, String>) + Send + 'static,
) {
    let id = command.id.clone();
    let text = to_json(&command);
    let json = (COMMAND_FIELD.to_owned(), Value::Private { text, sealed });
    let fields: Vec<(String, Value)> = std::iter::once(json)
        .chain(assets.into_iter().map(|(field, path)| (field, Value::Asset(path))))
        .collect();
    let fields: Vec<(&str, Value)> = fields.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let hint = [
        (
            COMMAND_FIELD,
            Value::Private {
                text: remember(&command),
                sealed: from.abilities.seal_all(),
            },
        ),
        (SEEN_FIELD, Value::Number(now())),
    ];
    let (record, presence) = (
        command.record(),
        from.device.map(|device| format!("{HERE_PREFIX}{device}")),
    );
    let mut records: Vec<ide_cloud::Record<'_>> = vec![(COMMAND_TYPE, &record, &fields)];
    if let Some(presence) = &presence {
        records.push((COMMAND_TYPE, presence, &hint));
    }
    cloud.save_all(&records, move |stored| match stored {
        Ok(()) => done(Ok(id)),
        Err(why) => stored_after_all(id, why.to_string(), done),
    });
}

/// Runs `work` on a thread of its own, as a request over the network waits for the server.
fn in_background(work: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new().name("companion-direct".into()).spawn(work) {
        eprintln!("companion: cannot reach the server directly: {error}");
    }
}

/// Writes into the presence record of the device `from` names that the app is in front and shows the threads of
/// `sessions` (E277); the command goes only there, among the hints, and replaces the `Watch` before it.
pub(crate) fn watch(cloud: &Cloud, from: Sender, sessions: Vec<String>) {
    let Some(device) = from.device else { return };
    let sent = now();
    let command = Command {
        id: command_id(sent),
        sent,
        action: Action::Watch { sessions },
    };
    let fields = [
        (
            COMMAND_FIELD,
            Value::Private {
                text: remember(&command),
                sealed: from.abilities.seal_all(),
            },
        ),
        (SEEN_FIELD, Value::Number(sent)),
    ];
    cloud.save(COMMAND_TYPE, &format!("{HERE_PREFIX}{device}"), &fields, |done| {
        if let Err(why) = done {
            eprintln!("companion: watch not written: {why}");
        }
    });
}

fn command_id(sent: f64) -> String {
    format!(
        "{:016x}-{:016x}",
        sent.to_bits(),
        RandomState::new().hash_one(sent.to_bits())
    )
}

/// The commands sent last, with `command` added, as the presence record carries them: a request that loses the race
/// for the record to another sent at the same time still leaves its command in the one that wins.
fn remember(command: &Command) -> String {
    static RECENT: std::sync::Mutex<Vec<Command>> = std::sync::Mutex::new(Vec::new());
    let mut recent = RECENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    recent.retain(|kept| command.sent - kept.sent <= ide_companion::HINT_KEEP_MS);
    if matches!(command.action, Action::Watch { .. }) {
        recent.retain(|kept| !matches!(kept.action, Action::Watch { .. }));
    }
    recent.push(command.clone());
    let excess = recent.len().saturating_sub(ide_companion::HINT_KEEP);
    recent.drain(..excess);
    ide_companion::hint_json(&recent)
}

/// A failed request can still have stored the command when only its presence record lost against another command's;
/// the command or the receipt of a Mac that already carried it out tells.
fn stored_after_all(id: String, why: String, done: impl FnOnce(Result<String, String>) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let names = [ide_companion::command_record(&id), ide_companion::receipt_record(&id)];
        let mut pending = Some((done, why));
        crate::app::with_cloud(mtm, |cloud| {
            let Some((done, why)) = pending.take() else { return };
            cloud.fetch_all(&names, &[COMMAND_FIELD], move |found| match found {
                Ok(records) if !records.is_empty() => done(Ok(id)),
                _ => done(Err(why)),
            });
        });
        if let Some((done, why)) = pending {
            done(Err(why));
        }
    });
}

/// Reads the thread of session `session` whole; `done` gets `None` when it is missing or could not be read.
pub(crate) fn thread(cloud: &Cloud, session: &str, done: impl FnOnce(Option<ThreadView>) + Send + 'static) {
    thread_read(cloud, session, true, move |read| {
        done(match read.map(|read| ThreadCopy::default().take(&read)) {
            Some(Taken::Changed(view)) => Some(*view),
            _ => None,
        });
    });
}

/// Reads the tail record of session `session`'s thread, and the thread record too when `whole`, in one request; `done`
/// gets `None` when they could not be read.
pub(crate) fn thread_read(
    cloud: &Cloud,
    session: &str,
    whole: bool,
    done: impl FnOnce(Option<ThreadRead>) + Send + 'static,
) {
    if let Some(server) = crate::direct::route(ide_companion::mac_prefix(session)) {
        let session = session.to_owned();
        return in_background(move || {
            let read = crate::direct::thread(&server, ide_product::VERSION, &session).ok();
            done(read.map(|thread| ThreadRead {
                tail: None,
                thread: Some(thread),
                whole: true,
            }));
        });
    }
    let (tail, thread) = (tail_record(session), thread_record(session));
    let mut names = vec![tail.clone()];
    if whole {
        names.push(thread.clone());
    }
    let hold = crate::app::push_hold();
    cloud.fetch_all(&names, &[THREAD_FIELD], move |found| {
        let _hold = hold;
        let records = match found {
            Ok(records) => records,
            Err(why) => {
                eprintln!("companion: thread not read: {why}");
                return done(None);
            }
        };
        let mut read = ThreadRead {
            whole,
            ..ThreadRead::default()
        };
        for (name, fields) in records {
            let text = fields.into_iter().find_map(|(key, value)| match value {
                value if key == THREAD_FIELD => value.text().map(str::to_owned),
                _ => None,
            });
            if name == tail {
                read.tail = text;
            } else if name == thread {
                read.thread = text;
            }
        }
        done(Some(read));
    });
}

/// What iOS gives a background push to report with.
type FetchDone = RcBlock<dyn Fn(UIBackgroundFetchResult)>;

/// A background push's wait for the reads and writes it started: iOS hears it is done once the last of them ended, or
/// when the app gives up on them.
pub(crate) struct PushWait {
    done: Mutex<Option<MainThreadBound<FetchDone>>>,
    /// A read or write joined the wait.
    joined: AtomicBool,
}

impl PushWait {
    pub(crate) fn new(mtm: MainThreadMarker, done: FetchDone) -> PushWait {
        PushWait {
            done: Mutex::new(Some(MainThreadBound::new(done, mtm))),
            joined: AtomicBool::new(false),
        }
    }

    pub(crate) fn joined(&self) {
        self.joined.store(true, Ordering::Relaxed);
    }

    /// Tells iOS the push was handled with `result`; only the first call counts.
    pub(crate) fn finish(&self, result: UIBackgroundFetchResult) {
        let Some(done) = self.done.lock().unwrap_or_else(PoisonError::into_inner).take() else {
            return;
        };
        DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                done.into_inner(mtm).call((result,));
            }
        });
    }
}

impl Drop for PushWait {
    fn drop(&mut self) {
        self.finish(if self.joined.load(Ordering::Relaxed) {
            UIBackgroundFetchResult::NewData
        } else {
            UIBackgroundFetchResult::NoData
        });
    }
}
