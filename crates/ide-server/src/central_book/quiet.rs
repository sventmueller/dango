//! The quiet hours (docs/phase-43.md, E631): every notice of the server passes a gate, which keeps it while the user
//! wants quiet and lets it out after. A reminder passes at any time.

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use ide_agent_host::notify::{Notice, Notifier};
use ide_automations::Moment;
use ide_core::LockRepairing;
use splat_i18n::{t, tf};

use super::Central;

/// How many notices come out one by one after the quiet; more become one.
const SINGLY: usize = 3;

/// What waits for the end of the quiet, and where it goes then.
#[derive(Default)]
pub(crate) struct Quiet {
    held: Mutex<Vec<Notice>>,
    through: Mutex<Option<Arc<dyn Notifier>>>,
}

/// The time of day where the server runs.
pub(super) fn moment() -> Option<Moment> {
    let tm = ide_core::clock::local_tm(crate::automation_book::now())?;
    Some(Moment::of(
        u16::try_from(tm.tm_hour).ok()?,
        u16::try_from(tm.tm_min).ok()?,
    ))
}

impl Quiet {
    pub(super) fn takes(&self, notifier: Arc<dyn Notifier>) {
        *self.through() = Some(notifier);
    }

    fn through(&self) -> MutexGuard<'_, Option<Arc<dyn Notifier>>> {
        self.through.lock_repairing("where notices go", |_| {})
    }

    fn held(&self) -> MutexGuard<'_, Vec<Notice>> {
        self.held.lock_repairing("the notices that wait", |_| {})
    }

    fn hold(&self, notice: &Notice) {
        let mut held = self.held();
        held.retain(|other| other.key != notice.key);
        held.push(notice.clone());
    }

    /// Posts `notice` whether the user wants quiet or not.
    pub(crate) fn remind(&self, notice: &Notice) {
        let through = self.through().clone();
        through
            .unwrap_or_else(|| Arc::new(ide_agent_host::notify::Logged))
            .post(notice);
    }

    /// Lets out what waits.
    fn let_out(&self) {
        let held = std::mem::take(&mut *self.held());
        if held.len() <= SINGLY {
            for notice in &held {
                self.remind(notice);
            }
            return;
        }
        self.remind(&Notice {
            key: "central-quiet".to_owned(),
            title: tf("{} Mitteilungen aus der Ruhezeit", &[&held.len().to_string()]),
            body: t("In der Zentrale steht, was auf dich wartet.").to_owned(),
        });
    }
}

impl Central {
    /// Lets the notices of the quiet hours out once those are over.
    pub(crate) fn look_at_quiet(&self) {
        if !self.quiet.held().is_empty() && !self.is_quiet() {
            self.quiet.let_out();
        }
    }
}

pub(super) struct Gate {
    pub(super) central: Weak<Central>,
    pub(super) inner: Arc<dyn Notifier>,
}

impl Notifier for Gate {
    fn post(&self, notice: &Notice) {
        match self.central.upgrade().filter(|central| central.is_quiet()) {
            Some(central) => central.quiet.hold(notice),
            None => self.inner.post(notice),
        }
    }
}
