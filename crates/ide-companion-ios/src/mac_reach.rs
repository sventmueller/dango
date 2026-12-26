//! Whether Dango answers on each Mac (E261): the Macs write when they last did while the app is in front here, the app
//! reads it every few seconds, shows a Mac that stopped and gives up waiting for its answers early.

use std::collections::HashMap;
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use ide_cloud::{Cloud, Value};
use ide_companion::{ALIVE_PREFIX, COMMAND_TYPE, SEEN_FIELD};
use objc2::MainThreadMarker;
use objc2_foundation::{NSNotificationCenter, NSString};

use crate::clock::local;
use crate::context::{with_cloud, with_reach};
use crate::reach::{Reach, rereads_list};
use crate::signals;

/// The notification that the reachability of a Mac may have changed.
pub(crate) const REACH: &str = "IDECompanionReach";

/// How long after coming to the front the app first reads, so a Mac has noticed it and answered.
const FIRST: Duration = Duration::from_secs(4);
/// How often the app reads while it is in front.
const EVERY: Duration = Duration::from_secs(10);
/// Forgets what was known, as the app comes to the front, and reads again shortly, as long as round `round` lasts.
pub(crate) fn start(mtm: MainThreadMarker, round: u64, current: fn(MainThreadMarker, u64) -> bool) {
    with_reach(mtm, Reach::front);
    later(FIRST, round, 0, current);
}

fn later(delay: Duration, round: u64, tick: u32, current: fn(MainThreadMarker, u64) -> bool) {
    let when = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if current(mtm, round) {
            if rereads_list(tick, crate::direct::lost_one()) {
                signals::refresh_macs();
            }
            if with_reach(mtm, Reach::begin) == Some(true) {
                let mut asked = false;
                with_cloud(mtm, |cloud| {
                    asked = true;
                    read(cloud);
                });
                if !asked {
                    with_reach(mtm, Reach::failed);
                }
            }
            later(EVERY, round, tick.wrapping_add(1), current);
        }
    });
}

fn read(cloud: &Cloud) {
    cloud.query(COMMAND_TYPE, &[SEEN_FIELD], |found| {
        let records = match found {
            Ok(records) => records,
            Err(why) => {
                eprintln!("companion: the times the Macs last answered were not read: {why}");
                DispatchQueue::main().exec_async(|| {
                    if let Some(mtm) = MainThreadMarker::new() {
                        with_reach(mtm, Reach::failed);
                    }
                });
                return;
            }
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
            let flipped = with_reach(mtm, |reach| reach.read(seen, local()));
            if flipped == Some(true) {
                crate::deliver::kick(mtm);
                // SAFETY: posting a named notification without object or user info has no further requirements.
                unsafe {
                    NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(REACH), None);
                };
            }
        });
    });
}
