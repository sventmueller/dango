//! The copies of unsaved text against a crash that are due, and where they go.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::lane::{Lane, Refused};
use ide_document::recovery::{Debounce, Recovery, RecoveryId};

use super::order::Order;

/// Writes the copies into the app's own data folder, apart from the disk lane, where a volume that stopped answering
/// may hold up every job behind it for minutes.
pub(crate) static COPIES: Lane = Lane::with_start("ide-recovery", 1, 64, ide_core::priority::background);

/// How long typing rests before a copy is written.
pub(crate) const QUIET: Duration = Duration::from_secs(2);

/// How long steady typing goes on before a copy is written all the same.
pub(crate) const LONGEST: Duration = Duration::from_secs(10);

/// A job for the copies' lane.
pub(crate) type Job = Box<dyn FnOnce() + Send>;

/// The copies of unsaved text that are due and when the timer that writes them fires.
pub(crate) struct RecoveryCopies {
    pub(crate) due: RefCell<Debounce>,
    /// When the timer that writes the copies due fires, if one is set.
    pub(crate) timer: Cell<Option<Instant>>,
    /// Where the copies go once the host said so, `None` once it had no answer for the session.
    pub(crate) place: OnceCell<Option<Recovery>>,
    /// Whether a copy waiting for the key was reported.
    pub(crate) waiting_told: Cell<bool>,
    pub(crate) order: Arc<Order>,
    /// The copies whose removal the lane refused, asked again from the timer rather than done on the main thread.
    pub(crate) removals: RefCell<BTreeSet<RecoveryId>>,
    pub(crate) lane: Box<dyn Fn(Job) -> Result<(), Refused>>,
}

impl Default for RecoveryCopies {
    fn default() -> Self {
        RecoveryCopies::on(Box::new(|job| COPIES.try_run(job)))
    }
}

impl RecoveryCopies {
    /// Copies whose jobs go to `lane`.
    pub(crate) fn on(lane: Box<dyn Fn(Job) -> Result<(), Refused>>) -> RecoveryCopies {
        RecoveryCopies {
            due: RefCell::new(Debounce::new(QUIET, LONGEST)),
            timer: Cell::new(None),
            place: OnceCell::new(),
            waiting_told: Cell::new(false),
            order: Arc::default(),
            removals: RefCell::default(),
            lane,
        }
    }
}
