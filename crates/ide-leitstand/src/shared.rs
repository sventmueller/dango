//! What the Leitstand holds across folders.

use ide_factory::quota::QuotaBook;

use super::day::Day;
use super::power::Power;

/// What holds across folders.
#[derive(Default)]
pub(super) struct Shared {
    pub(super) quitting: bool,
    pub(super) ticking: bool,
    pub(super) ticks: u64,
    /// The daily account across projects.
    pub(super) day: Day,
    /// The quotas across projects, once read.
    pub(super) quotas: QuotaBook,
    pub(super) read: bool,
    pub(super) power: Power,
    /// Whether the look for due recurring orders is scheduled.
    pub(super) recurring: bool,
    /// When orders last asked for an account whose share is not used up, wall clock in milliseconds.
    pub(super) share_asked: Option<u64>,
}
