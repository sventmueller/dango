//! Writing what this Mac has open as one record, a moment after it changed.

use std::time::{Duration, Instant};

use ide_cloud::{Priority, Value};
use ide_companion::{FIELD, RECORD_TYPE};
use ide_core::explain::Explained;
use ide_core::main_thread::main_after;

use crate::back::{on_main, soon_or_after, state};
use crate::host::installed;
use crate::report::{modes_now, report};
use crate::snapshot::snapshot;
use crate::state::State;
use crate::upload::{After, Turn};
use crate::{notices, thread_records};

/// How long until a write or an opening of the link that failed is tried again.
pub(crate) const RETRY: Duration = Duration::from_secs(10);

/// How often the Mac writes the record at most; the first change after a quiet second goes at once, the ones after it
/// gather, so a burst of tab dots becomes one record.
const SETTLE: Duration = Duration::from_secs(1);

/// How long changes gather into one write while no iPhone was in front lately (E280).
const SETTLE_AWAY: Duration = Duration::from_secs(10);

/// Renew the snapshot's server timestamp even when its contents have not changed.
const HEARTBEAT: Duration = Duration::from_secs(60);

/// Tells the server about the windows, when one is connected.
pub fn report_now(cx: &State) {
    let reporter = cx.reporter.borrow().clone();
    if let Some(reporter) = reporter {
        reporter(report(cx));
    }
}

/// The workspaces or their sessions changed; the record follows a moment later.
pub fn changed() {
    let Some(cx) = installed().map(|host| host.state()) else {
        return;
    };
    if cx.link().is_none() && cx.reporter.borrow().is_none() {
        return;
    }
    let window = if cx.commands.in_front() { SETTLE } else { SETTLE_AWAY };
    if let Some(wait) = cx.settle.changed(Instant::now(), window) {
        soon_or_after(wait, || publish(&state()));
    }
}

/// An agent tab changed or closed; its record follows a moment later.
pub fn thread_changed() {
    if let Some(host) = installed() {
        let cx = host.state();
        thread_records::changed(&cx);
        if cx.reporter.borrow().is_some() && modes_now() != cx.modes_reported.get() {
            changed();
        }
    }
}

/// The command poll also renews the snapshot when no workspace changed.
pub(crate) fn heartbeat(cx: &State) {
    if !cx.settle.pending() && cx.due.get().is_none_or(|due| Instant::now() >= due) {
        publish(cx);
    }
}

pub(crate) fn publish(cx: &State) {
    cx.settle.fired(Instant::now());
    report_now(cx);
    let Some(open) = cx.link.get() else {
        return;
    };
    let turn = cx.upload.borrow_mut().turn(Instant::now());
    match turn {
        Turn::Waits => return,
        Turn::Removes => {
            return open.cloud.delete(&open.record, move |done| {
                finished(
                    done.map_err(|why| Explained(why.to_string())),
                    "taking this instance off the iPhone",
                );
            });
        }
        Turn::MaySave => {}
    }
    let Some(link) = cx.link() else {
        return;
    };
    let snapshot = snapshot(cx, &link.mac, &link.prefix);
    notices::publish(cx, link, &snapshot);
    let json = snapshot.to_json();
    let now = Instant::now();
    if *cx.last.borrow() == json && cx.due.get().is_some_and(|due| now < due) {
        return;
    }
    cx.last.replace(json.clone());
    cx.due.set(Some(now + HEARTBEAT));
    cx.upload.borrow_mut().saves();
    link.cloud
        .at(Priority::State)
        .save(RECORD_TYPE, &link.record, &[(FIELD, Value::Text(json))], move |done| {
            finished(
                done.map_err(|why| Explained(why.to_string())),
                "writing the workspaces for the iPhone",
            );
        });
}

fn finished(done: Result<(), Explained>, what: &'static str) {
    on_main(move |cx| ended(cx, done, what));
}

/// The request under way for the record ended as `done`; starts what follows it.
pub(crate) fn ended(cx: &State, done: Result<(), Explained>, what: &'static str) {
    let now = Instant::now();
    let after = cx.upload.borrow_mut().ended(done.is_ok(), now, now + RETRY);
    if let Err(why) = done {
        ide_core::diag::report(what, why);
        cx.last.borrow_mut().clear();
        cx.due.set(Some(now + RETRY));
    }
    match after {
        After::Removal => publish(cx),
        After::RemovalLater => main_after(RETRY, || remove_again(&state())),
        After::Nothing | After::Save if cx.enabled.get() && cx.due.get().is_none() => publish(cx),
        After::Save => changed(),
        After::Nothing => {}
    }
}

/// Sends an owed removal whose pause is over, also while the link is off.
pub(crate) fn remove_again(cx: &State) {
    let due = cx.upload.borrow().is_removal_due(Instant::now());
    if due {
        publish(cx);
    }
}
