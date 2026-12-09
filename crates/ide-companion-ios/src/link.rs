//! The link to the Macs through the shared CloudKit container: the app reads every Mac's snapshot, subscribes to their
//! changes, and answers a Mac's pings with a pong that carries when the push arrived, so the Mac can time the way.

use std::time::{SystemTime, UNIX_EPOCH};

use ide_cloud::{Cloud, Value, record_of_push};
use ide_companion::{FIELD, RECORD_TYPE, Snapshot, Snapshots};
use ide_product::ICLOUD_CONTAINER;
use objc2_foundation::{NSDictionary, NSNotificationCenter, NSString};

/// The notification the screens reload on: a push, or the app coming to the front.
pub(crate) const CHANGED: &str = "IDECompanionChanged";
const PINGS: &str = "pings";
const MACS: &str = "macs";

/// Milliseconds since 1970, on the clock the simulator shares with its Mac.
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Opens the container and makes sure the subscriptions to the Macs' snapshots and pings exist.
pub(crate) fn open() -> Cloud {
    let cloud = Cloud::new(ICLOUD_CONTAINER);
    cloud.account(|account| eprintln!("companion: iCloud account {account:?}"));
    for (id, kind) in [(MACS, RECORD_TYPE), (PINGS, "Ping")] {
        cloud.subscribe(id, kind, true, "", move |done| {
            eprintln!("companion: subscription to {id} {done:?}");
        });
    }
    cloud
}

/// Tells the screens to reload.
pub(crate) fn announce() {
    // SAFETY: posting a named notification without object or user info has no further requirements.
    unsafe { NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(CHANGED), None) };
}

/// Reads every Mac's snapshot; `done` gets `None` when CloudKit could not be asked.
pub(crate) fn snapshots(cloud: &Cloud, done: impl FnOnce(Option<Snapshots>) + Send + 'static) {
    cloud.query(RECORD_TYPE, &[FIELD], move |found| match found {
        Ok(records) => {
            let snapshots = records
                .iter()
                .flat_map(|(_, fields)| fields)
                .filter_map(|(_, value)| match value {
                    Value::Text(text) => Snapshot::from_json(text),
                    Value::Number(_) => None,
                })
                .collect();
            done(Some(Snapshots(snapshots)));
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
