//! A measurement of the way to the iPhone companion app through CloudKit: with `IDE_COMPANION_PROBE=<count>` a build
//! signed by `cargo xtask run --icloud` saves that many pings and prints, for each, how long saving took, when the
//! companion's push arrived and when its pong was back. The simulator shares the Mac's clock, so the times are exact.

use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_cloud::{Cloud, Value};
use ide_product::ICLOUD_CONTAINER;

const VARIABLE: &str = "IDE_COMPANION_PROBE";
/// How long a pong may take before the ping counts as lost.
const PATIENCE: Duration = Duration::from_secs(60);
/// The pause between two pings, so one push does not wait behind the other.
const PAUSE: Duration = Duration::from_secs(5);

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Starts the measurement when the variable asks for one.
pub(crate) fn start() {
    let Some(count) = std::env::var(VARIABLE).ok().and_then(|v| v.parse::<usize>().ok()) else {
        return;
    };
    if let Err(why) = crate::util::spawn("companion-probe", move || measure(count)) {
        eprintln!("probe: not started: {why}");
    }
}

fn measure(count: usize) {
    let cloud = Cloud::new(ICLOUD_CONTAINER);
    let (tx, rx) = mpsc::channel();
    cloud.account(move |account| {
        let _ = tx.send(account);
    });
    eprintln!("probe: iCloud account {:?}", rx.recv_timeout(PATIENCE));
    let run = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    for n in 0..count {
        ping(&cloud, &format!("ping-{run}-{n}"));
        std::thread::sleep(PAUSE);
    }
    eprintln!("probe: done");
}

fn ping(cloud: &Cloud, name: &str) {
    let sent = now();
    let (tx, rx) = mpsc::channel();
    cloud.save("Ping", name, &[("sent", Value::Number(sent))], move |done| {
        let _ = tx.send(done);
    });
    match rx.recv_timeout(PATIENCE) {
        Ok(Ok(())) => {}
        other => {
            eprintln!("probe: {name} not saved: {other:?}");
            return;
        }
    }
    let saved = now() - sent;
    let pong = format!("pong-{name}");
    while now() - sent < PATIENCE.as_secs_f64() * 1000.0 {
        let (tx, rx) = mpsc::channel();
        cloud.fetch(&pong, &["received"], move |found| {
            let _ = tx.send(found);
        });
        if let Ok(Ok(Some(fields))) = rx.recv_timeout(PATIENCE) {
            let back = now() - sent;
            let there = fields.iter().find_map(|(key, value)| match (key.as_str(), value) {
                ("received", Value::Number(at)) => Some(at - sent),
                _ => None,
            });
            eprintln!("probe: {name} saved {saved:.0} ms, push after {there:.0?} ms, pong back after {back:.0} ms");
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    eprintln!(
        "probe: {name} saved {saved:.0} ms, no pong within {} s",
        PATIENCE.as_secs()
    );
}
