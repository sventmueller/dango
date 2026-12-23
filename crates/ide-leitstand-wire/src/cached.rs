//! The factory's answers as a client keeps them between reads (E460): two are equal when the orders are the same,
//! whenever each was read, and the times an answer counts up go on from when it came.

use ide_factory::metrics::Metrics;
use ide_factory::panel::{Board, Fleet, Panel};
use serde::de::DeserializeOwned;

use super::{Notices, ReviewFiles, Working};
use ide_leitstand_model::detail::Detail;
use ide_leitstand_model::draft::{Draft, DraftContext};
use ide_leitstand_model::setup::Setup;

/// An answer a client keeps and hands out until the next one; equality leaves out when it was read.
pub trait Kept: Clone + PartialEq + DeserializeOwned + 'static {
    /// Moves the times that count up on by `ms`, the time since the answer came.
    fn age(&mut self, _ms: u64) {}
}

impl<T: Kept> Kept for Option<T> {
    fn age(&mut self, ms: u64) {
        if let Some(answer) = self {
            answer.age(ms);
        }
    }
}

impl Kept for Panel {
    fn age(&mut self, ms: u64) {
        Panel::age(self, ms);
    }
}

impl Kept for Board {
    fn age(&mut self, ms: u64) {
        Board::age(self, ms);
    }
}

impl Kept for Fleet {
    fn age(&mut self, ms: u64) {
        Fleet::age(self, ms);
    }
}

impl Kept for Detail {
    fn age(&mut self, ms: u64) {
        Detail::age(self, ms);
    }
}

impl Kept for bool {}
impl Kept for String {}
impl Kept for Metrics {}
impl Kept for Notices {}
impl Kept for DraftContext {}
impl Kept for Setup {}
impl Kept for Vec<Draft> {}
impl Kept for ReviewFiles {}
impl Kept for Working {}
