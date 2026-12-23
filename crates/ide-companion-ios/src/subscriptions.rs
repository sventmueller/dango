//! Opening the app's container in iCloud with what it subscribes to.

use ide_cloud::{Cloud, Push};
use ide_companion::{
    ASK_ALLOW, ASK_CATEGORY, ASK_ENTRY, ASK_TYPE, RECORD_TYPE, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE,
};
use ide_product::ICLOUD_CONTAINER;

const PINGS: &str = "pings";
const MACS: &str = "macs";
const THREADS: &str = "threads";
const WAITS: &str = "waits";
const ASKS: &str = "asks";

/// Opens the container and makes sure the subscriptions exist: silent ones to the Macs' snapshots and pings, and
/// visible ones to the notices that an agent waits or asks for permission. Threads have none, as an open thread reads
/// itself every second (E279), so the one earlier versions made is removed.
pub(crate) fn open() -> Cloud {
    let cloud = Cloud::new(ICLOUD_CONTAINER);
    cloud.account(|account| eprintln!("companion: iCloud account {account:?}"));
    crate::deliver::check_account(&cloud);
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
