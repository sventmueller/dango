//! Whether Dango answers on each Mac (E261): the Macs write when they last did while the app is in front here, the app
//! reads it every few seconds, shows a Mac that stopped and gives up waiting for its answers early.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use ide_cloud::{Cloud, Value};
use ide_companion::{ALIVE_FRESH_MS, ALIVE_PREFIX, COMMAND_TYPE, SEEN_FIELD};
use objc2::MainThreadMarker;
use objc2_foundation::{NSNotificationCenter, NSString};

use crate::app::{with_cloud, with_reach};
use crate::link::{self, now};

/// The notification that the reachability of a Mac may have changed.
pub(crate) const REACH: &str = "IDECompanionReach";

/// How long after coming to the front the app first reads, so a Mac has noticed it and answered.
const FIRST: Duration = Duration::from_secs(4);
/// How often the app reads while it is in front.
const EVERY: Duration = Duration::from_secs(10);
/// Every how many reads the shown list of workspaces is read again in full, about every 30 s; at every read while a
/// server only the direct way leads to does not answer, as nothing else tells that it is back.
const LIST_EVERY: u32 = 3;

/// When Dango last answered on each Mac, by the Mac's prefix.
#[derive(Default)]
pub(crate) struct Reach {
    seen: RefCell<HashMap<String, f64>>,
    /// Whether the times were read since the app came to the front, before which nothing is known.
    known: Cell<bool>,
    /// A read is on its way.
    reading: Cell<bool>,
    /// Which Macs answered by the last read the screens were told of.
    fresh: RefCell<Option<HashMap<String, bool>>>,
}

/// Forgets what was known, as the app comes to the front, and reads again shortly, as long as round `round` lasts.
pub(crate) fn start(mtm: MainThreadMarker, round: u64, current: fn(MainThreadMarker, u64) -> bool) {
    with_reach(mtm, |reach| {
        reach.known.set(false);
        reach.reading.set(false);
        reach.fresh.replace(None);
    });
    later(FIRST, round, 0, current);
}

fn later(delay: Duration, round: u64, tick: u32, current: fn(MainThreadMarker, u64) -> bool) {
    let when = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if current(mtm, round) {
            if tick.is_multiple_of(LIST_EVERY) || crate::direct::lost_one() {
                link::refresh_macs();
            }
            if with_reach(mtm, |reach| !reach.reading.replace(true)) == Some(true) {
                let mut asked = false;
                with_cloud(mtm, |cloud| {
                    asked = true;
                    read(cloud);
                });
                if !asked {
                    with_reach(mtm, |reach| reach.reading.set(false));
                }
            }
            later(EVERY, round, tick.wrapping_add(1), current);
        }
    });
}

fn read(cloud: &Cloud) {
    cloud.query(COMMAND_TYPE, &[SEEN_FIELD], |found| {
        let Ok(records) = found else {
            DispatchQueue::main().exec_async(|| {
                if let Some(mtm) = MainThreadMarker::new() {
                    with_reach(mtm, |reach| reach.reading.set(false));
                }
            });
            return;
        };
        let seen: HashMap<String, f64> = records
            .into_iter()
            .filter_map(|(name, fields)| {
                let prefix = name.strip_prefix(ALIVE_PREFIX)?.to_owned();
                fields.into_iter().find_map(|(key, value)| match value {
                    Value::Number(at) if key == SEEN_FIELD => Some((prefix.clone(), at)),
                    _ => None,
                })
            })
            .collect();
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let flipped = with_reach(mtm, |reach| {
                reach.reading.set(false);
                let fresh = freshness(&seen, now());
                *reach.seen.borrow_mut() = seen;
                reach.known.set(true);
                let changed = reach.fresh.borrow().as_ref() != Some(&fresh);
                if changed {
                    reach.fresh.replace(Some(fresh));
                }
                changed
            });
            if flipped == Some(true) {
                crate::outbox::deliver::kick(mtm);
                // SAFETY: posting a named notification without object or user info has no further requirements.
                unsafe {
                    NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(REACH), None);
                };
            }
        });
    });
}

/// Whether Dango answered on each Mac of `seen` recently enough at `now`.
fn freshness(seen: &HashMap<String, f64>, now: f64) -> HashMap<String, bool> {
    seen.iter()
        .map(|(prefix, at)| (prefix.clone(), now - at < ALIVE_FRESH_MS))
        .collect()
}

/// Whether Dango answers on the Mac of `prefix`: `None` while that is not known yet, else `Some` with whether it does
/// and when it last did, if ever.
pub(crate) fn reachable(mtm: MainThreadMarker, prefix: &str) -> Option<(bool, Option<f64>)> {
    with_reach(mtm, |reach| {
        if !reach.known.get() {
            return None;
        }
        let last = reach.seen.borrow().get(prefix).copied();
        Some((last.is_some_and(|at| now() - at < ALIVE_FRESH_MS), last))
    })
    .flatten()
}
