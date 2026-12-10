//! Every agent tab of this Mac as a `Thread` record for the iPhone, written 0.2 s after it changed and only
//! when it did, and a `Wait` record for each request that waits, whose creation the iPhone shows as a notification
//! (E241); a permission it can allow or refuse once goes as an `Ask` record, whose notification has those buttons
//! (E251).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use ide_cloud::Value;
use ide_companion::{
    ASK_ALLOW, ASK_DENY, ASK_ENTRY, ASK_TYPE, Request, RequestKind, THREAD_BYTES, THREAD_FIELD, THREAD_TYPE,
    ThreadView, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE, fit, thread_record, to_json, wait_record,
};
use ide_core::main_thread::{main_after, main_soon};

use super::Link;
use super::view::{Head, view, with_settings};
use crate::context::AppContext;
use crate::window::workspaces::{agent_session, agent_status, title_of, workspace_id};

/// How long changes of the threads gather before the Mac writes them.
const SETTLE: Duration = Duration::from_millis(200);
/// How long a thread whose text the agent still writes waits between two records, so the text grows in steps.
const STREAM_STEP: Duration = Duration::from_millis(1000);

/// What the Mac last wrote of the threads and whether a write is due.
#[derive(Default)]
pub(super) struct Threads {
    pending: Cell<bool>,
    /// The JSON last written by session, and when.
    written: RefCell<HashMap<String, (String, Instant)>>,
    /// The `Wait` records written, by name.
    waits: RefCell<HashSet<String>>,
}

/// A request that waits, as its `Wait` record says it.
struct Wait {
    record: String,
    title: String,
    text: String,
    session: String,
    /// The request's entry with the ids of its choices that allow once and refuse, for an `Ask` record.
    ask: Option<(u64, String, String)>,
}

/// The choices of permission request `request` that allow it once and refuse it, when it has both.
fn ask_of(request: &Request) -> Option<(String, String)> {
    if request.kind != RequestKind::Permission {
        return None;
    }
    let allow = request.choices.iter().find(|c| c.allows && !c.always)?;
    let deny = request.choices.iter().find(|c| !c.allows)?;
    Some((allow.id.clone(), deny.id.clone()))
}

/// An agent tab changed or closed; its record follows a moment later.
pub(crate) fn changed(cx: &AppContext) {
    let publisher = cx.companion();
    if publisher.link().is_none() || publisher.threads.pending.replace(true) {
        return;
    }
    let back = cx.back();
    main_after(SETTLE, move || {
        back.with(|cx| publish(cx));
    });
}

/// Writes every agent tab again, such as when the link was turned on after the tabs opened.
pub(super) fn republish(cx: &AppContext) {
    cx.companion().threads.written.borrow_mut().clear();
    changed(cx);
}

fn publish(cx: &AppContext) {
    let publisher = cx.companion();
    let threads = &publisher.threads;
    threads.pending.set(false);
    let Some(link) = publisher.link() else {
        return;
    };
    let mut seen = HashSet::new();
    let mut waits = Vec::new();
    let mut later = false;
    for controller in cx.windows().all().iter().filter(|c| !c.is_closed()) {
        let workspace = workspace_id(&link.prefix, controller);
        let name = title_of(controller);
        for tab in ide_ui_agent::of_workspace(&**controller) {
            let Some(session) = agent_session(&workspace, &tab) else {
                continue;
            };
            let head = Head {
                session: &session,
                workspace: &workspace,
                title: tab.title(),
                status: agent_status(&tab),
            };
            let mut thread = view(head, &tab.view_snapshot());
            with_settings(&mut thread, ide_ui_agent::settings(&tab));
            fit(&mut thread, THREAD_BYTES);
            // A question still streaming in has no answers yet, and its notice would stay without its text.
            let ready = thread.requests.iter().filter(|request| !request.choices.is_empty());
            waits.extend(ready.map(|request| Wait {
                record: wait_record(&session, request.entry),
                title: format!("{name} · {}", thread.title),
                text: request.title.clone(),
                session: session.clone(),
                ask: ask_of(request).map(|(allow, deny)| (request.entry, allow, deny)),
            }));
            later |= write(cx, link, threads, &session, &thread);
            seen.insert(session);
        }
    }
    threads.written.borrow_mut().retain(|session, _| {
        let keep = seen.contains(session);
        if !keep {
            delete(
                link,
                &thread_record(session),
                "removing a closed agent thread for the iPhone",
            );
        }
        keep
    });
    notify(link, threads, waits);
    if later {
        changed(cx);
    }
}

/// Writes `thread` as session `session`'s record unless it did not change; true when it waits for a later round,
/// as the agent still writes and the last record is too recent.
fn write(cx: &AppContext, link: &Link, threads: &Threads, session: &str, thread: &ThreadView) -> bool {
    let json = to_json(thread);
    let mut written = threads.written.borrow_mut();
    if let Some((last, at)) = written.get(session) {
        if *last == json {
            return false;
        }
        if thread.lines.iter().any(|line| line.streaming) && at.elapsed() < STREAM_STEP {
            return true;
        }
    }
    written.insert(session.to_owned(), (json.clone(), Instant::now()));
    super::commands::latency(&format!("thread write {session}"));
    let (back, session) = (cx.back(), session.to_owned());
    link.cloud.save(
        THREAD_TYPE,
        &thread_record(&session),
        &[(THREAD_FIELD, Value::Text(json.clone()))],
        move |done| {
            if let Err(why) = done {
                ide_core::diag::report("writing an agent thread for the iPhone", why);
                main_soon(move || {
                    back.with(|cx| forget(cx, &session, &json));
                });
            }
        },
    );
    false
}

/// Has the next round write session `session` again, as its record `json` did not arrive.
fn forget(cx: &AppContext, session: &str, json: &str) {
    let mut written = cx.companion().threads.written.borrow_mut();
    if written.get(session).is_some_and(|(last, _)| last == json) {
        written.remove(session);
    }
}

/// Writes a `Wait` record for each request of `waits` that has none yet and removes those of requests that no
/// longer wait.
fn notify(link: &Link, threads: &Threads, waits: Vec<Wait>) {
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
pub(super) fn sweep(cx: &AppContext, link: &Link) {
    let kinds: [(&str, &[&str]); 3] = [
        (THREAD_TYPE, &["thread-"]),
        (WAIT_TYPE, &["wait-", "done-", "order-", "ci-"]),
        (ASK_TYPE, &["wait-"]),
    ];
    for (kind, starts) in kinds {
        let mine: Vec<String> = starts.iter().map(|start| format!("{start}{}-", link.prefix)).collect();
        let back = cx.back();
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

fn swept(cx: &AppContext, names: Vec<String>) {
    let publisher = cx.companion();
    let Some(link) = publisher.link() else {
        return;
    };
    let threads = &publisher.threads;
    let live: HashSet<String> = threads
        .written
        .borrow()
        .keys()
        .map(|session| thread_record(session))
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

#[cfg(test)]
mod tests {
    use ide_companion::Choice;

    use super::*;

    fn choice(id: &str, allows: bool, always: bool) -> Choice {
        Choice {
            id: id.into(),
            label: id.into(),
            allows,
            always,
        }
    }

    fn request(kind: RequestKind, choices: Vec<Choice>) -> Request {
        Request {
            entry: 3,
            kind,
            title: "Run ls".into(),
            detail: String::new(),
            choices,
        }
    }

    #[test]
    fn a_permission_asks_with_its_once_allowing_and_its_refusing_choice() {
        let choices = vec![
            choice("always", true, true),
            choice("once", true, false),
            choice("deny", false, false),
        ];
        assert_eq!(
            ask_of(&request(RequestKind::Permission, choices.clone())),
            Some(("once".to_owned(), "deny".to_owned()))
        );
        assert_eq!(ask_of(&request(RequestKind::Question, choices)), None);
        let only_always = vec![choice("always", true, true), choice("deny", false, false)];
        assert_eq!(ask_of(&request(RequestKind::Permission, only_always)), None);
        assert_eq!(
            ask_of(&request(RequestKind::Permission, vec![choice("once", true, false)])),
            None
        );
    }
}
