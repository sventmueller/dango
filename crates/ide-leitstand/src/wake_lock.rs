//! Keeping the Mac awake while orders run (E169, A18), and the Mac's sleep, wake and battery as inputs (E168).

use std::path::Path;

use ide_factory::InputKind;

use super::Leitstand;
use super::delivery::{AppNews, Delivery};
use super::power::{Activity, on_battery};
use crate::Host;

/// Whether a self-test runs, which must not keep the Mac awake.
fn in_selftest() -> bool {
    std::env::var_os("IDE_SELFTEST").is_some()
}

/// Whether the folder's factory at `root` holds the wake lock for `running` orders; the activity follows the sum.
pub(super) fn hold(leitstand: &Leitstand, root: &Path, hold: bool, running: usize) {
    #[cfg(feature = "selftest")]
    leitstand.probe.note_wake(hold);
    let mut shared = leitstand.shared.borrow_mut();
    let power = &mut shared.power;
    if hold {
        power.holders.insert(root.to_path_buf(), running);
    } else {
        power.holders.remove(root);
    }
    let total: usize = power.holders.values().sum();
    power.activity = None;
    if total == 0 || in_selftest() {
        return;
    }
    let reason = splat_i18n::tf("Aufträge laufen: {}", &[&total.to_string()]);
    power.activity = Some(Activity::begin(&reason));
}

/// Has the host tell of the Mac's sleep and wake, once.
pub(super) fn watch_sleep(leitstand: &Leitstand, cx: &dyn Host) {
    if leitstand.shared.borrow().power.sleep.is_some() {
        return;
    }
    let back = leitstand.back();
    let watch = cx.watch_sleep(Box::new(move |asleep| {
        back.deliver(Delivery::App(AppNews::Sleep(asleep)))
    }));
    leitstand.shared.borrow_mut().power.sleep = Some(watch);
}

/// Reads the power source and tells every folder when it changed (E169).
pub(super) fn poll_battery(leitstand: &Leitstand, cx: &dyn Host) {
    let Some(now) = on_battery() else { return };
    let changed = leitstand.shared.borrow_mut().power.battery.replace(now) != Some(now);
    if changed {
        leitstand.broadcast(cx, &InputKind::Battery(now));
    }
}

/// The power source as last read, for a folder whose factory starts now.
pub(super) fn battery(leitstand: &Leitstand) -> Option<bool> {
    leitstand.shared.borrow().power.battery.or_else(on_battery)
}
