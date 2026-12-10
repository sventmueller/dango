//! The link to the Macs through the shared CloudKit container: the app reads every Mac's snapshot, subscribes to their
//! changes, and answers a Mac's pings with a pong that carries when the push arrived, so the Mac can time the way.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ide_cloud::{Cloud, Push, Value, record_of_push};
use ide_companion::{
    ASK_ALLOW, ASK_CATEGORY, ASK_DENY, ASK_ENTRY, ASK_TYPE, Action, COMMAND_FIELD, COMMAND_TYPE, Command, FIELD,
    HERE_PREFIX, Publication, RECORD_TYPE, SEEN_FIELD, Snapshot, Snapshots, THREAD_FIELD, THREAD_TYPE, Taken,
    ThreadCopy, ThreadRead, ThreadView, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE, tail_record, thread_record,
    to_json,
};
use ide_product::ICLOUD_CONTAINER;
use objc2_foundation::{NSDictionary, NSNotificationCenter, NSString};

/// The notification the screens reload on: a push, or the app coming to the front.
pub(crate) const CHANGED: &str = "IDECompanionChanged";
/// A refresh of just the workspace list: periodic, or a push about a Mac's snapshot.
pub(crate) const REFRESH_MACS: &str = "IDECompanionRefreshMacs";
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

/// Opens the container and makes sure the subscriptions exist: silent ones to the Macs' snapshots, pings and
/// threads, and visible ones to the notices that an agent waits or asks for permission.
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
        keys: &[WAIT_SESSION, ASK_ENTRY, ASK_ALLOW, ASK_DENY],
    };
    for (id, kind, push) in [
        (MACS, RECORD_TYPE, Push::Silent),
        (PINGS, "Ping", Push::Silent),
        (THREADS, THREAD_TYPE, Push::Silent),
        (WAITS, WAIT_TYPE, wait),
        (ASKS, ASK_TYPE, ask),
    ] {
        cloud.subscribe(id, kind, push, move |done| {
            eprintln!("companion: subscription to {id} {done:?}");
        });
    }
    cloud
}

/// Tells the screens to reload.
pub(crate) fn announce() {
    post(CHANGED);
}

pub(crate) fn refresh_macs() {
    post(REFRESH_MACS);
}

/// Tells the screens what push `user_info` is about, so each reads only what changed: a Mac's snapshot reloads the
/// list, a thread record its screen; the notices and pings have their own ways, and a push of no record reloads all.
pub(crate) fn pushed(user_info: &NSDictionary) {
    match record_of_push(user_info) {
        Some(record) if record.starts_with("mac-") => refresh_macs(),
        Some(record) if record.starts_with("thread-") || record.starts_with("tail-") => {
            let record = NSString::from_str(&record);
            // SAFETY: posting a named notification with a string object and without user info has no further
            // requirements.
            unsafe {
                NSNotificationCenter::defaultCenter()
                    .postNotificationName_object(&NSString::from_str(THREAD_PUSHED), Some(&record));
            }
        }
        Some(_) => {}
        None => announce(),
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
    cloud.query_modified(RECORD_TYPE, &[FIELD], move |found| match found {
        Ok(records) => {
            let publications = records
                .into_iter()
                .filter_map(|record| {
                    let modified = record.modified?;
                    let snapshot = record.fields.into_iter().find_map(|(key, value)| match value {
                        Value::Text(text) if key == FIELD => Snapshot::from_json(&text),
                        _ => None,
                    })?;
                    Some(Publication {
                        record: record.name,
                        modified,
                        snapshot,
                    })
                })
                .collect();
            done(Some(publications));
        }
        Err(why) => {
            eprintln!("companion: snapshots not read: {why}");
            done(None);
        }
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
    cloud.save("Pong", &format!("pong-{ping}"), &fields, move |done| {
        eprintln!("companion: pong for {ping} {done:?}");
    });
}

/// Writes `action` as a command for its Mac, with the files of `assets` in the record's fields of those names, and in
/// the same request into the presence record of device `here`, which the Macs read without the delay of a query;
/// `done` gets the command's id once CloudKit stored it.
pub(crate) fn send(
    cloud: &Cloud,
    here: Option<String>,
    action: Action,
    assets: Vec<(String, PathBuf)>,
    done: impl FnOnce(Result<String, String>) + Send + 'static,
) {
    let sent = now();
    let id = format!(
        "{:016x}-{:016x}",
        sent.to_bits(),
        RandomState::new().hash_one(sent.to_bits())
    );
    let command = Command {
        id: id.clone(),
        sent,
        action,
    };
    let json = (COMMAND_FIELD.to_owned(), Value::Text(to_json(&command)));
    let fields: Vec<(String, Value)> = std::iter::once(json)
        .chain(assets.into_iter().map(|(field, path)| (field, Value::Asset(path))))
        .collect();
    let fields: Vec<(&str, Value)> = fields.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let hint = [
        (COMMAND_FIELD, Value::Text(remember(&command))),
        (SEEN_FIELD, Value::Number(now())),
    ];
    let (record, presence) = (command.record(), here.map(|device| format!("{HERE_PREFIX}{device}")));
    let mut records: Vec<ide_cloud::Record<'_>> = vec![(COMMAND_TYPE, &record, &fields)];
    if let Some(presence) = &presence {
        records.push((COMMAND_TYPE, presence, &hint));
    }
    cloud.save_all(&records, move |stored| match stored {
        Ok(()) => done(Ok(id)),
        Err(why) => stored_after_all(id, why, done),
    });
}

/// The commands sent last, with `command` added, as the presence record carries them: a request that loses the race
/// for the record to another sent at the same time still leaves its command in the one that wins.
fn remember(command: &Command) -> String {
    static RECENT: std::sync::Mutex<Vec<Command>> = std::sync::Mutex::new(Vec::new());
    let mut recent = RECENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    recent.retain(|kept| command.sent - kept.sent <= ide_companion::HINT_KEEP_MS);
    recent.push(command.clone());
    let excess = recent.len().saturating_sub(ide_companion::HINT_KEEP);
    recent.drain(..excess);
    ide_companion::hint_json(&recent)
}

/// A failed request can still have stored the command when only its presence record lost against another command's;
/// the command or the receipt of a Mac that already carried it out tells.
fn stored_after_all(id: String, why: String, done: impl FnOnce(Result<String, String>) + Send + 'static) {
    let names = [ide_companion::command_record(&id), ide_companion::receipt_record(&id)];
    Cloud::new(ICLOUD_CONTAINER).fetch_all(&names, &[COMMAND_FIELD], move |found| match found {
        Ok(records) if !records.is_empty() => done(Ok(id)),
        _ => done(Err(why)),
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
    let (tail, thread) = (tail_record(session), thread_record(session));
    let mut names = vec![tail.clone()];
    if whole {
        names.push(thread.clone());
    }
    cloud.fetch_all(&names, &[THREAD_FIELD], move |found| {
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
                Value::Text(text) if key == THREAD_FIELD => Some(text),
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
