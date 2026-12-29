//! The state of the central workspace a server keeps, which `central` works with.

mod hands;
pub(crate) mod moving;
pub(crate) mod quiet;
pub(crate) mod talking;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use ide_agent_host::notify::Notifier;
use ide_central::Book;
use ide_central::right::Right;
use ide_central::wire::CentralOverview;
use ide_core::{IgnoringPoison, LockRepairing};
use ide_wire::capability::CENTRAL;
use ide_wire::{Refusal, refusal};
use splat_i18n::t;

pub(crate) use hands::Hand;

/// How long it goes without news before it looks once more, for what gives none, such as a pipeline.
const AGAIN: Duration = Duration::from_secs(30);

/// The central workspace a server keeps; none until `central::start`.
#[derive(Default)]
pub(crate) struct Central {
    pub(crate) book: OnceLock<Mutex<Book>>,
    /// Whether it may work here.
    pub(crate) right: OnceLock<Mutex<Right>>,
    /// Where the folders of its sealed files are.
    pub(crate) base: OnceLock<PathBuf>,
    /// Whether this server has one from the start, as the user's own on a Mac.
    pub(crate) is_born: AtomicBool,
    hands: hands::Hands,
    pub(crate) moving: moving::Moving,
    pub(crate) talking: talking::Talking,
    pub(crate) quiet: quiet::Quiet,
    shown: Mutex<CentralOverview>,
    news: Bell,
    /// Rings when a reminder or a report changed, so that its time may be another.
    pub(crate) plans: Bell,
}

/// Wakes a thread that waits for something.
#[derive(Default)]
pub(crate) struct Bell {
    rang: Mutex<bool>,
    heard: Condvar,
}

impl Bell {
    pub(crate) fn ring(&self) {
        *self.rang() = true;
        self.heard.notify_all();
    }

    fn rang(&self) -> MutexGuard<'_, bool> {
        self.rang.lock_repairing("the news of the central workspace", |_| {})
    }

    /// Waits until it rings, or as long as `most`.
    pub(crate) fn wait(&self, most: Duration) {
        let rang = self.rang();
        let (mut rang, _) = (self.heard.wait_timeout_while(rang, most, |rang| !*rang)).ignoring_poison();
        *rang = false;
    }
}

impl Central {
    /// Whether clients may hear of one here: one that works, or that the user can have work again.
    pub(crate) fn is_kept(&self) -> bool {
        let is_here = || self.right().is_some_and(|right| right.is_here());
        self.book.get().is_some() && (self.is_born() || is_here())
    }

    pub(crate) fn is_born(&self) -> bool {
        self.is_born.load(Ordering::SeqCst)
    }

    pub(crate) fn right(&self) -> Option<MutexGuard<'_, Right>> {
        // Each change is on the disk before it is in memory, so one that broke off left nothing half done.
        Some(
            self.right
                .get()?
                .lock_repairing("the right to the central workspace", |_| {}),
        )
    }

    /// The folder of the sealed files of the one here.
    pub(crate) fn sealed(&self) -> Option<PathBuf> {
        let name = self.right()?.folder()?.to_owned();
        Some(self.base.get()?.join(name))
    }

    /// The folders with sealed files of any here, old ones and one that arrives among them.
    pub(crate) fn all_sealed(&self) -> Vec<PathBuf> {
        let names = self.right().map(|right| right.folders()).unwrap_or_default();
        let base = self.base.get().into_iter();
        base.flat_map(|base| names.iter().map(|name| base.join(name))).collect()
    }

    /// Whether the right to work is here alone.
    pub(crate) fn is_active(&self) -> bool {
        self.right().is_some_and(|right| right.is_active())
    }

    /// Whether it works here and the user has it switched on.
    pub(crate) fn is_on(&self) -> bool {
        self.is_active() && self.book().is_ok_and(|book| book.is_on())
    }

    /// Why the one here takes nothing now.
    fn stopped(right: &Right) -> Option<&'static str> {
        if right.is_active() {
            None
        } else if right.leaving().is_some() {
            Some(t(
                "Die Zentrale zieht gerade um und nimmt nichts an. Unter „Server“ setzt du den Umzug fort oder kehrst zurück.",
            ))
        } else if right.is_here() {
            Some(t(
                "Auch ein verbundener Server hat eine Zentrale. Entscheide unter „Server“, welche bleibt.",
            ))
        } else {
            Some(t("Die Zentrale arbeitet auf einem anderen Server."))
        }
    }

    /// Lets something change what the one here keeps or does, until the hand is dropped; refused while it does not work.
    pub(crate) fn enter(self: &Arc<Central>) -> Result<Hand, Refusal> {
        let right = self.right().ok_or_else(|| crate::calls::no_addon(CENTRAL))?;
        if let Some(why) = Central::stopped(&right) {
            return Err(Refusal::coded(refusal::FAILED, why));
        }
        // While the right is held, so that whoever takes it away finds this hand.
        Ok(self.hands.lend(self))
    }

    /// Waits up to `limit` until no hand is lent any more; whether that is so. None is lent anew while it is stopped.
    pub(crate) fn wait_let_go(&self, limit: Duration) -> bool {
        self.hands.wait(limit)
    }

    /// Something the overview shows may read differently now.
    pub(crate) fn stir(&self) {
        self.news.ring();
    }

    /// Whether notices wait now, as the user wants quiet.
    pub(crate) fn is_quiet(&self) -> bool {
        let hours = self.is_on().then(|| self.book().ok()?.quiet()).flatten();
        hours.is_some_and(|hours| quiet::moment().is_some_and(|now| hours.holds(now)))
    }

    /// `inner` with a gate before it that is shut while the user wants quiet.
    pub(crate) fn gate(self: &Arc<Central>, inner: Arc<dyn Notifier>) -> Arc<dyn Notifier> {
        self.quiet.takes(Arc::clone(&inner));
        Arc::new(quiet::Gate {
            central: Arc::downgrade(self),
            inner,
        })
    }

    pub(crate) fn book(&self) -> Result<MutexGuard<'_, Book>, Refusal> {
        let book = self.book.get().ok_or_else(|| crate::calls::no_addon(CENTRAL))?;
        Ok(book.lock_repairing("the central workspace", |_| {}))
    }

    /// The overview as it was put together last.
    pub(crate) fn shown(&self) -> MutexGuard<'_, CentralOverview> {
        self.shown.lock_repairing("the overview", |_| {})
    }

    /// Waits for news, or a while without any.
    pub(crate) fn wait(&self) {
        self.news.wait(AGAIN);
    }
}

/// Where a server whose own state is `file` keeps the folder of its central workspace.
pub(crate) fn folder(file: &Path) -> PathBuf {
    file.with_file_name("central")
}
