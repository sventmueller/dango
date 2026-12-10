//! Every agent tab of this Mac as a `Thread` record for the iPhone, written 0.2 s after it changed and only
//! when it did, and a `Wait` record for each request that waits, whose creation the iPhone shows as a notification
//! (E241); a permission it can allow or refuse once goes as an `Ask` record, whose notification has those buttons
//! (E251). Each write also saves a tail record with the lines that changed since the whole thread was last saved, and
//! while the agent writes only that ([`ide_companion::ThreadTail`]). A tab whose thread, title, status and settings
//! stayed is not looked at again; the others are built on a worker thread.

mod build;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_cloud::Value;
use ide_companion::{
    ASK_ALLOW, ASK_DENY, ASK_ENTRY, ASK_TYPE, THREAD_FIELD, THREAD_TYPE, ThreadView, WAIT_SESSION, WAIT_TEXT,
    WAIT_TITLE, WAIT_TYPE, tail_record, thread_record,
};
use ide_core::lane::WORK;
use ide_core::main_thread::{main_after, main_soon};

use self::build::{Built, Job, Key, Wait, Write};
use super::view::Head;
use crate::Link;
use crate::snapshot::{agent_session, agent_status, workspace_id};
use crate::{State, host};

/// How long changes of the threads gather before the Mac writes them.
const SETTLE: Duration = Duration::from_millis(200);
/// How long a thread whose text the agent still writes waits between two records, so the text grows in steps.
const STREAM_STEP: Duration = Duration::from_millis(1000);

/// What the Mac last wrote of the threads and whether a write is due.
#[derive(Default)]
pub(super) struct Threads {
    pending: Cell<bool>,
    /// What was last built and written of each session.
    written: RefCell<HashMap<String, Written>>,
    /// The sessions of the agent tabs the last round found open; a record built for another one is dropped.
    open: RefCell<HashSet<String>>,
    /// The sessions whose record a worker builds.
    building: RefCell<HashSet<String>>,
    /// The `Wait` records written, by name.
    waits: RefCell<HashSet<String>>,
}

/// What the Mac last built and wrote of a session's thread.
struct Written {
    /// The tab as it was when its record was built; `None` has the next round build it again.
    key: Option<Key>,
    /// The hash of the thread's JSON as built.
    hash: u64,
    /// The revision of the last write.
    revision: u64,
    /// The whole thread as last saved, with its revision.
    base: Option<(u64, Arc<ThreadView>)>,
    /// When the record was last written.
    at: Instant,
    /// A save of the record is under way.
    saving: bool,
    /// The agent still wrote a line when it was built.
    streaming: bool,
    waits: Vec<Wait>,
}

/// An agent tab changed or closed; its record follows a moment later.
pub(crate) fn changed(cx: &State) {
    let publisher = cx;
    if publisher.link().is_none() || publisher.threads.pending.replace(true) {
        return;
    }
    let back = crate::Back;
    main_after(SETTLE, move || {
        back.with(publish);
    });
}

/// Writes every agent tab again, such as when the link was turned on after the tabs opened.
pub(super) fn republish(cx: &State) {
    for written in cx.threads.written.borrow_mut().values_mut() {
        forget(written);
    }
    changed(cx);
}

/// Has the next round build and write the whole thread again, keeping its notices.
fn forget(written: &mut Written) {
    written.key = None;
    written.base = None;
    written.hash = 0;
}

fn publish(cx: &State) {
    let publisher = cx;
    let threads = &publisher.threads;
    threads.pending.set(false);
    let Some(link) = publisher.link() else {
        return;
    };
    let mut open = HashSet::new();
    let mut later = false;
    for workspace in host().workspaces() {
        let id = workspace_id(cx, &link.prefix, workspace);
        let name = host().title(workspace);
        for tab in ide_ui_agent::of_workspace(&workspace) {
            let Some(session) = agent_session(&id, &tab) else {
                continue;
            };
            open.insert(session.clone());
            let head = Head {
                session,
                workspace: id.clone(),
                title: tab.title(),
                status: agent_status(&tab),
                reasons: ide_ui_agent::hears_reasons(&tab),
            };
            later |= look_at(cx, &tab, head, &name);
        }
    }
    threads.written.borrow_mut().retain(|session, _| {
        let keep = open.contains(session);
        if !keep {
            for record in [thread_record(session), tail_record(session)] {
                delete(link, &record, "removing a closed agent thread for the iPhone");
            }
        }
        keep
    });
    *threads.open.borrow_mut() = open;
    notify(link, threads);
    if later {
        changed(cx);
    }
}

/// Has a worker build the record of `tab`, named by `head`, in the workspace named `name`, unless nothing it is built
/// from changed; true when it waits for a later round, as the last record is too recent or still being saved.
fn look_at(cx: &State, tab: &ide_ui_agent::AgentTab, head: Head, name: &str) -> bool {
    let threads = &cx.threads;
    let session = head.session.clone();
    if threads.building.borrow().contains(&session) {
        return true;
    }
    let thread = tab.view_snapshot();
    let key = Key::new(&thread, head, ide_ui_agent::settings(tab), name.to_owned());
    let job = {
        let written = threads.written.borrow();
        let last = written.get(&session);
        if let Some(last) = last {
            if last.key.as_ref() == Some(&key) {
                return false;
            }
            if last.saving || last.streaming && last.at.elapsed() < STREAM_STEP {
                return true;
            }
        }
        Job {
            key,
            thread,
            base: last.and_then(|last| last.base.clone()),
            last: last.map(|last| last.hash),
            revision: revision_after(last.map(|last| last.revision)),
        }
    };
    threads.building.borrow_mut().insert(session.clone());
    let (back, built_session) = (cx.back(), session.clone());
    let queued = WORK.ask(
        move || build::build(job),
        move |built| {
            main_soon(move || {
                back.with(|cx| built_one(cx, &built_session, built));
            });
        },
    );
    if queued.is_err() {
        threads.building.borrow_mut().remove(&session);
        return true;
    }
    false
}

/// A revision after `last`: the time in milliseconds, which also tells apart the records of an earlier run.
fn revision_after(last: Option<u64>) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
    last.map_or(now, |last| now.max(last + 1))
}

/// Takes in the record a worker built for session `session`; `None` after a panic, which the next change retries.
fn built_one(cx: &State, session: &str, built: Option<Built>) {
    let threads = &cx.threads;
    threads.building.borrow_mut().remove(session);
    let (Some(link), Some(built)) = (cx.link(), built) else {
        return;
    };
    if !threads.open.borrow().contains(session) {
        return;
    }
    let write = {
        let mut written = threads.written.borrow_mut();
        let entry = written.entry(session.to_owned()).or_insert_with(|| Written {
            key: None,
            hash: 0,
            revision: 0,
            base: None,
            at: Instant::now(),
            saving: false,
            streaming: false,
            waits: Vec::new(),
        });
        entry.key = Some(built.key);
        entry.hash = built.hash;
        entry.streaming = built.streaming;
        entry.waits = built.waits;
        if let Some(write) = &built.write {
            entry.revision = write.revision;
            entry.at = Instant::now();
            entry.saving = true;
            if let Some(base) = &write.base {
                entry.base = Some(base.clone());
            }
        }
        built.write
    };
    if let Some(write) = write {
        save(cx, link, session, write);
    }
    notify(link, threads);
}

/// Saves `write` as session `session`'s records in one request: the tail, and the whole thread when it carries it.
fn save(cx: &State, link: &Link, session: &str, write: Write) {
    super::commands::latency(&format!(
        "thread write {session} {} bytes",
        write.tail.len() + write.thread.as_ref().map_or(0, String::len)
    ));
    let (tail_name, thread_name) = (tail_record(session), thread_record(session));
    let tail = [(THREAD_FIELD, Value::Text(write.tail))];
    let whole = write.thread.map(|thread| [(THREAD_FIELD, Value::Text(thread))]);
    let mut records: Vec<ide_cloud::Record<'_>> = vec![(THREAD_TYPE, &tail_name, &tail)];
    if let Some(whole) = &whole {
        records.push((THREAD_TYPE, &thread_name, whole));
    }
    let (back, session, revision) = (cx.back(), session.to_owned(), write.revision);
    link.cloud.save_all(&records, move |done| {
        let ok = match done {
            Ok(()) => true,
            Err(why) => {
                ide_core::diag::report("writing an agent thread for the iPhone", why);
                false
            }
        };
        main_soon(move || {
            back.with(|cx| saved(cx, &session, revision, ok));
        });
    });
}

/// The save of revision `revision` of session `session`'s record ended; one that failed is written whole again.
fn saved(cx: &State, session: &str, revision: u64, ok: bool) {
    if let Some(written) = cx.threads.written.borrow_mut().get_mut(session)
        && written.revision == revision
    {
        written.saving = false;
        if !ok {
            forget(written);
        }
    }
    if !ok {
        changed(cx);
    }
}

/// Writes a `Wait` record for each request that waits and has none yet and removes those of requests that no longer
/// wait.
fn notify(link: &Link, threads: &Threads) {
    let waits: Vec<Wait> = threads
        .written
        .borrow()
        .values()
        .flat_map(|written| written.waits.iter().cloned())
        .collect();
    let mut written = threads.waits.borrow_mut();
    let wanted: HashSet<String> = waits.iter().map(|wait| wait.record.clone()).collect();
    for wait in waits {
        if !written.insert(wait.record.clone()) {
            continue;
        }
        let mut fields = vec![
            (WAIT_TITLE, Value::Text(wait.title)),
            (WAIT_TEXT, Value::Text(wait.text)),
            (WAIT_SESSION, Value::Text(wait.session)),
        ];
        let kind = match wait.ask {
            Some((entry, allow, deny)) => {
                #[expect(clippy::cast_precision_loss, reason = "entry ids stay far below 2^53")]
                fields.push((ASK_ENTRY, Value::Number(entry as f64)));
                fields.push((ASK_ALLOW, Value::Text(allow)));
                fields.push((ASK_DENY, Value::Text(deny)));
                ASK_TYPE
            }
            None => WAIT_TYPE,
        };
        link.cloud.save(kind, &wait.record, &fields, |done| {
            if let Err(why) = done {
                ide_core::diag::report("telling the iPhone that an agent waits", why);
            }
        });
    }
    written.retain(|record| {
        let keep = wanted.contains(record);
        if !keep {
            delete(link, record, "removing an answered request for the iPhone");
        }
        keep
    });
}

fn delete(link: &Link, record: &str, what: &'static str) {
    link.cloud.delete(record, move |done| {
        if let Err(why) = done {
            ide_core::diag::report(what, why);
        }
    });
}

/// Removes the thread, wait and notice records an earlier run of this Mac left, which no open tab writes any more.
pub(super) fn sweep(link: &Link) {
    let kinds: [(&str, &[&str]); 3] = [
        (THREAD_TYPE, &["thread-", "tail-"]),
        (WAIT_TYPE, &["wait-", "done-", "order-", "ci-"]),
        (ASK_TYPE, &["wait-"]),
    ];
    for (kind, starts) in kinds {
        let mine: Vec<String> = starts.iter().map(|start| format!("{start}{}-", link.prefix)).collect();
        let back = crate::Back;
        link.cloud.query(kind, &[WAIT_SESSION], move |found| match found {
            Ok(records) => {
                let names: Vec<String> = records
                    .into_iter()
                    .map(|(name, _)| name)
                    .filter(|name| mine.iter().any(|start| name.starts_with(start)))
                    .collect();
                main_soon(move || {
                    back.with(|cx| swept(cx, names));
                });
            }
            Err(why) => ide_core::diag::report("reading the agent threads left for the iPhone", why),
        });
    }
}

fn swept(cx: &State, names: Vec<String>) {
    let publisher = cx;
    let Some(link) = publisher.link() else {
        return;
    };
    let threads = &publisher.threads;
    let live: HashSet<String> = threads
        .written
        .borrow()
        .keys()
        .chain(threads.building.borrow().iter())
        .flat_map(|session| [thread_record(session), tail_record(session)])
        .collect();
    for name in names {
        if !live.contains(&name) && !threads.waits.borrow().contains(&name) {
            delete(
                link,
                &name,
                "removing an agent thread an earlier run left for the iPhone",
            );
        }
    }
}
