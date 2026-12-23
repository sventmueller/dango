//! Every agent tab of this Mac as a `Thread` record for the iPhone, written when it changed, at most every 0.2 s, and
//! only when it did, and a `Wait` record for each request that waits, whose creation the iPhone shows as a
//! notification (E241); a permission it can allow or refuse once goes as an `Ask` record, whose notification has
//! those buttons (E251). Each write also saves a tail record with the lines that changed since the whole thread was
//! last saved, and while the agent writes only that ([`ide_companion::ThreadTail`]). A tab whose thread, title, status
//! and settings stayed is not looked at again; the others are built on a worker thread. While an agent waits, App Nap
//! is held off for a few seconds, so its notice does not wait for a napping timer.

mod batch;
mod build;
mod mask;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_cloud::{Priority, Value};
use ide_companion::{
    ASK_ALLOW, ASK_DENY, ASK_ENTRY, ASK_TOKEN, ASK_TYPE, Notice, Status, THREAD_FIELD, THREAD_TYPE, ThreadView,
    WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE, tail_record, thread_record,
};
use ide_core::lane::WORK;
use ide_core::main_thread::{main_after, main_soon};
use splat_i18n::tf;

use self::batch::{Batch, Due};
use self::build::{Built, Job, Key, Wait, Write};
use self::mask::Masks;
use super::view::Head;
use crate::Link;
use crate::State;
use crate::awake::Awake;
use crate::host::sidebar_host;
use crate::settle::Settle;
use crate::snapshot::{agent_session, agent_status, workspace_id};
use crate::viewers::Want;

/// How often the Mac writes the threads at most; the first change after a quiet window goes at once.
const SETTLE: Duration = Duration::from_millis(200);
/// How long App Nap stays off after an agent was seen waiting, enough to build and save its `Wait` record.
const WAIT_HOLD: Duration = Duration::from_secs(5);
/// How long a thread whose text the agent still writes waits between two records, so the text grows in steps.
const STREAM_STEP: Duration = Duration::from_millis(1000);
/// How long after a notification CloudKit refused the Mac tries it again.
const ALERT_RETRY: Duration = Duration::from_secs(10);

/// What the Mac last wrote of the threads and whether a write is due.
#[derive(Default)]
pub(super) struct Threads {
    settle: Settle,
    /// Holds App Nap off while an agent waits, until [`Threads::awake_until`].
    awake: Awake,
    awake_until: Cell<Option<Instant>>,
    /// What was last built and written of each session.
    written: RefCell<HashMap<String, Written>>,
    /// The sessions of the agent tabs the last round found open; a record built for another one is dropped.
    open: RefCell<HashSet<String>>,
    /// The sessions whose record a worker builds.
    building: RefCell<HashSet<String>>,
    /// The `Wait` records written, by name.
    waits: RefCell<HashSet<String>>,
    /// The `Wait` records being saved.
    sending: RefCell<HashSet<String>>,
    /// The `Wait` records held back beyond the notifications a minute (E275).
    held: RefCell<HashSet<String>>,
    /// The record of the notification that says how many more wait.
    summary: RefCell<Option<String>>,
    /// The records due for the iPhone, one request at a time (E278).
    batch: RefCell<Batch>,
    /// A request of the batch waits for its gap to pass.
    flushing: Cell<bool>,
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
    /// The lines as last masked, which a build borrows.
    masks: Masks,
    /// An iPhone looked at it in the last round; one that starts to gets the whole thread, as the records may be gone.
    shown: bool,
}

/// An agent tab changed or closed; its record follows a moment later.
pub(crate) fn changed(cx: &State) {
    if cx.link().is_none() {
        return;
    }
    if cx.threads.awake_until.get().is_none() && any_waits() {
        hold_awake(&cx.threads);
    }
    let Some(wait) = cx.threads.settle.changed(Instant::now(), SETTLE) else {
        return;
    };
    let back = crate::Back;
    crate::soon_or_after(wait, move || {
        back.with(publish);
    });
}

/// Whether an agent tab of an open workspace waits for the user.
fn any_waits() -> bool {
    sidebar_host().workspaces().into_iter().any(|workspace| {
        ide_ui_agent::of_workspace(&workspace)
            .iter()
            .any(|tab| agent_status(tab) == ide_companion::Status::Waiting)
    })
}

/// Holds App Nap off for [`WAIT_HOLD`] from now: in a Mac app in the background it stretches the timers of the rounds
/// to seconds, and the iPhone's notice that an agent waits would wait for them, also while the iPhone app is closed.
fn hold_awake(threads: &Threads) {
    let first = threads.awake_until.replace(Some(Instant::now() + WAIT_HOLD)).is_none();
    if first {
        threads.awake.set(true, "Telling the iPhone that an agent waits");
        main_after(WAIT_HOLD, move || {
            crate::Back.with(|cx| release_awake(&cx.threads));
        });
    }
}

/// Lets App Nap back once the hold ran out, or checks again when it was renewed meanwhile.
fn release_awake(threads: &Threads) {
    let Some(until) = threads.awake_until.get() else {
        return;
    };
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        threads.awake_until.set(None);
        threads.awake.set(false, "");
    } else {
        main_after(left, move || {
            crate::Back.with(|cx| release_awake(&cx.threads));
        });
    }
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
    threads.settle.fired(Instant::now());
    let Some(link) = publisher.link() else {
        return;
    };
    let want = super::commands::want(cx);
    let mut open = HashSet::new();
    let mut later = false;
    for workspace in sidebar_host().workspaces() {
        let id = workspace_id(cx, &link.prefix, workspace);
        let name = sidebar_host().title(workspace);
        for tab in ide_ui_agent::of_workspace(&workspace) {
            let Some(session) = agent_session(&id, &tab) else {
                continue;
            };
            open.insert(session.clone());
            let declinable = (tab.view_snapshot().pending_requests().iter())
                .filter(|entry| ide_ui_agent::declinable(&tab, &entry.kind))
                .map(|entry| entry.id.get())
                .collect();
            let head = Head {
                session,
                workspace: id.clone(),
                title: tab.title(),
                status: agent_status(&tab),
                reasons: ide_ui_agent::hears_reasons(&tab),
                declinable,
                commands: ide_ui_agent::prompt_commands(&tab),
            };
            later |= look_at(cx, &tab, head, &name, &want);
        }
    }
    threads.written.borrow_mut().retain(|session, _| {
        let keep = open.contains(session);
        if !keep {
            threads.batch.borrow_mut().forget(session);
            for record in [thread_record(session), tail_record(session)] {
                delete(link, &record, "removing a closed agent thread for the iPhone");
            }
        }
        keep
    });
    *threads.open.borrow_mut() = open;
    notify(cx, link);
    if later {
        changed(cx);
    }
}

/// Has a worker build the record of `tab` when an iPhone looks at it (`want`), it waits for the user or its notices
/// may have to go; true when it waits for a later round, as the last record is too recent or still being saved.
fn look_at(cx: &State, tab: &ide_ui_agent::AgentTab, head: Head, name: &str, want: &Want) -> bool {
    let threads = &cx.threads;
    let session = head.session.clone();
    if threads.building.borrow().contains(&session) {
        return true;
    }
    let shown = want.includes(&session);
    let waiting = head.status == Status::Waiting;
    let thread = tab.view_snapshot();
    let key = Key::new(&thread, head, ide_ui_agent::settings(tab), name.to_owned());
    let job = {
        let mut written = threads.written.borrow_mut();
        let mut last = written.get_mut(&session);
        if let Some(last) = &mut last {
            if shown && !last.shown {
                forget(last);
            }
            last.shown = shown;
            if last.key.as_ref() == Some(&key) {
                return false;
            }
            if last.saving || last.streaming && last.at.elapsed() < STREAM_STEP {
                return true;
            }
        }
        // Unseen and not waiting, a thread is only noted as changed; its key stays, so a later look builds it.
        if !shown && !waiting && last.as_ref().is_none_or(|last| last.waits.is_empty()) {
            return false;
        }
        Job {
            key,
            thread,
            base: last.as_ref().and_then(|last| last.base.clone()),
            last: last.as_ref().map(|last| last.hash),
            revision: revision_after(last.as_ref().map(|last| last.revision)),
            masks: last
                .as_mut()
                .map(|last| std::mem::take(&mut last.masks))
                .unwrap_or_default(),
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
            masks: Masks::default(),
            shown: super::commands::want(cx).includes(session),
        });
        entry.key = Some(built.key);
        entry.hash = built.hash;
        entry.streaming = built.streaming;
        entry.waits = built.waits;
        entry.masks = built.masks;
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
        let urgent = super::commands::want(cx).includes(session) || has_waits(cx, session);
        due(cx, session, write, urgent);
    }
    notify(cx, link);
}

/// Whether session `session` has a request waiting, as last built.
fn has_waits(cx: &State, session: &str) -> bool {
    (cx.threads.written.borrow().get(session)).is_some_and(|written| !written.waits.is_empty())
}

/// Puts `write` among the records due for session `session`: the tail, and the whole thread when it carries it.
fn due(cx: &State, session: &str, write: Write, urgent: bool) {
    super::commands::latency(&format!(
        "thread write {session} {} bytes",
        write.tail.len() + write.thread.as_ref().map_or(0, String::len)
    ));
    let mut records = vec![(tail_record(session), write.tail)];
    records.extend(write.thread.map(|thread| (thread_record(session), thread)));
    cx.threads.batch.borrow_mut().push(Due {
        session: session.to_owned(),
        revision: write.revision,
        records,
        urgent,
    });
    flush(cx);
}

/// Saves the records due in one request, once the one under way ended and its gap passed.
fn flush(cx: &State) {
    let Some(link) = cx.link() else {
        return;
    };
    let threads = &cx.threads;
    let now = Instant::now();
    let Some(wait) = threads.batch.borrow().wait(now) else {
        return;
    };
    if !wait.is_zero() {
        if !threads.flushing.replace(true) {
            main_after(wait, || {
                crate::Back.with(|cx| {
                    cx.threads.flushing.set(false);
                    flush(cx);
                });
            });
        }
        return;
    }
    let Some(taken) = threads.batch.borrow_mut().take(now) else {
        return;
    };
    let fields: Vec<(String, [(&str, Value); 1])> = (taken.iter())
        .flat_map(|due| &due.records)
        .map(|(name, json)| {
            (
                name.clone(),
                [(THREAD_FIELD, super::commands::private(cx, json.clone()))],
            )
        })
        .collect();
    let records: Vec<ide_cloud::Record<'_>> = (fields.iter())
        .map(|(name, fields)| (THREAD_TYPE, name.as_str(), &fields[..]))
        .collect();
    let priority = if taken.iter().any(|due| due.urgent) {
        Priority::Watched
    } else {
        Priority::Bulk
    };
    let done: Vec<(String, u64)> = taken.into_iter().map(|due| (due.session, due.revision)).collect();
    let back = cx.back();
    link.cloud.at(priority).save_all(&records, move |result| {
        let ok = match result {
            Ok(()) => true,
            Err(why) => {
                ide_core::diag::report("writing agent threads for the iPhone", why);
                false
            }
        };
        main_soon(move || {
            back.with(|cx| {
                cx.threads.batch.borrow_mut().sent();
                for (session, revision) in &done {
                    saved(cx, session, *revision, ok);
                }
                flush(cx);
            });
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

/// Writes a `Wait` record for each request that waits and has none yet, up to the notifications a minute and beyond
/// that one that says how many more wait, and removes those of requests that no longer wait.
fn notify(cx: &State, link: &Link) {
    let threads = &cx.threads;
    let waits: Vec<Wait> = threads
        .written
        .borrow()
        .values()
        .flat_map(|written| written.waits.iter().cloned())
        .collect();
    let wanted: HashSet<String> = waits.iter().map(|wait| wait.record.clone()).collect();
    let now = millis_now();
    for wait in waits {
        let record = wait.record.clone();
        let known = threads.waits.borrow().contains(&record)
            || threads.sending.borrow().contains(&record)
            || threads.held.borrow().contains(&record);
        if known {
            continue;
        }
        if cx.alerts.borrow_mut().allow(now) {
            threads.sending.borrow_mut().insert(record);
            send_wait(cx, link, wait);
        } else {
            threads.held.borrow_mut().insert(record);
        }
    }
    threads.held.borrow_mut().retain(|record| wanted.contains(record));
    summarize(cx, link, now);
    threads.waits.borrow_mut().retain(|record| {
        let keep = wanted.contains(record);
        if !keep {
            delete(link, record, "removing an answered request for the iPhone");
        }
        keep
    });
}

/// Saves the `Wait` or `Ask` record of `wait`; it counts as written once CloudKit took it, else it goes again later.
fn send_wait(cx: &State, link: &Link, wait: Wait) {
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
            fields.push((ASK_TOKEN, Value::Text(wait.token)));
            ASK_TYPE
        }
        None => WAIT_TYPE,
    };
    let (back, record) = (cx.back(), wait.record);
    link.cloud
        .at(Priority::Control)
        .save(kind, &record.clone(), &fields, move |done| {
            let ok = done.is_ok();
            if let Err(why) = done {
                ide_core::diag::report("telling the iPhone that an agent waits", why);
            }
            main_soon(move || {
                back.with(|cx| {
                    cx.threads.sending.borrow_mut().remove(&record);
                    if ok {
                        cx.threads.waits.borrow_mut().insert(record);
                    } else {
                        main_after(ALERT_RETRY, || {
                            crate::Back.with(changed);
                        });
                    }
                });
            });
        });
}

/// Writes the notification that says how many requests wait beyond those told one by one, at most once a minute, and
/// removes it once none is held back.
fn summarize(cx: &State, link: &Link, now: f64) {
    let threads = &cx.threads;
    let held = threads.held.borrow().len();
    if held == 0 {
        if let Some(record) = threads.summary.borrow_mut().take() {
            delete(link, &record, "removing the count of waiting requests for the iPhone");
        }
        return;
    }
    if !cx.alerts.borrow_mut().allow_summary(now) {
        return;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a positive time in ms"
    )]
    let record = Notice::Many(link.prefix.clone()).record(now as u64);
    let fields = [
        (WAIT_TITLE, Value::Text(link.mac.clone())),
        (
            WAIT_TEXT,
            Value::Text(tf("Weitere Anfragen warten auf dich: {}", &[&held.to_string()])),
        ),
        (WAIT_SESSION, Value::Text(String::new())),
    ];
    link.cloud
        .at(Priority::Control)
        .save(WAIT_TYPE, &record, &fields, |done| {
            if let Err(why) = done {
                ide_core::diag::report("telling the iPhone how many requests wait", why);
            }
        });
    if let Some(old) = threads.summary.borrow_mut().replace(record) {
        delete(link, &old, "removing the count of waiting requests for the iPhone");
    }
}

fn millis_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

fn delete(link: &Link, record: &str, what: &'static str) {
    link.cloud.at(Priority::Bulk).delete(record, move |done| {
        if let Err(why) = done {
            ide_core::diag::report(what, why);
        }
    });
}

/// Removes the thread, wait and notice records an earlier run of this Mac left, which no open tab writes any more.
pub(super) fn sweep(link: &Link) {
    let kinds: [(&str, &[&str]); 3] = [
        (THREAD_TYPE, &["thread-", "tail-"]),
        (WAIT_TYPE, &["wait-", "done-", "order-", "ci-", "many-"]),
        (ASK_TYPE, &["wait-"]),
    ];
    for (kind, starts) in kinds {
        let mine: Vec<String> = starts.iter().map(|start| format!("{start}{}-", link.prefix)).collect();
        let back = crate::Back;
        link.cloud
            .at(Priority::Bulk)
            .query(kind, &[WAIT_SESSION], move |found| match found {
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
            let back = cx.back();
            let gone = name.clone();
            link.cloud.at(Priority::Bulk).delete(&name, move |done| {
                if let Err(why) = done {
                    ide_core::diag::report("removing an agent thread an earlier run left for the iPhone", why);
                }
                main_soon(move || {
                    back.with(|cx| unswept(cx, &gone));
                });
            });
        }
    }
}

/// The sweep removed record `name`; a tab that wrote it since, whose save the bulk delete may have overtaken, writes
/// its whole thread again.
fn unswept(cx: &State, name: &str) {
    let mut rewrite = false;
    for (session, written) in cx.threads.written.borrow_mut().iter_mut() {
        if thread_record(session) == name || tail_record(session) == name {
            forget(written);
            rewrite = true;
        }
    }
    if rewrite {
        changed(cx);
    }
}

#[cfg(test)]
mod tests;
