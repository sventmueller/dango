//! The service a folder's remote is on: what the app last found of it, and work with it on the CI lane.

use std::time::Instant;

use ide_factory::ids::BranchName;

use crate::ForgeHost;
use crate::model::detail::ForgeAccess;

/// What the app last found of a folder's service for publishing.
#[derive(Default)]
pub(super) struct Forge {
    pub(super) access: ForgeAccess,
    /// The branch the remote's HEAD points at.
    pub(super) default_branch: Option<BranchName>,
    pub(super) read: Option<Instant>,
    pub(super) reading: bool,
}

/// Runs `work` on the CI lane and hands its result to `done` on the main thread, `None` if it panicked; false when
/// the lane is full.
pub(super) fn on_lane<T: Send + 'static>(
    forge: &dyn ForgeHost,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(Option<T>) + Send + 'static,
) -> bool {
    forge.on_lane(Box::new(move || {
        let result = ide_core::lane::contained(work);
        ide_core::main_thread::main_soon(move || done(result));
    }))
}
