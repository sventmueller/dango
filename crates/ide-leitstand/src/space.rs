//! The space the worktrees of a folder's orders take, which the fleet line shows.

use std::path::{Path, PathBuf};

use super::delivery::{Delivery, RepositoryNews};
use super::{Back, manifest};

/// Measures the space the folder's worktrees take on the upkeep lane and hands it to the fleet line.
pub(super) fn measure_space(back: &Back, root: &Path) {
    let size = manifest::Size::of(ide_git::thread_trees::folder(root));
    measure_on(back.clone(), root.to_path_buf(), size);
}

/// Measures on in steps, so the settings and the state the lane also writes wait for none of the gigabytes a build
/// folder holds.
fn measure_on(back: Back, root: PathBuf, mut size: manifest::Size) {
    let queued = ide_core::lane::UPKEEP.try_run(move || {
        if size.step() {
            measure_on(back, root, size);
        } else {
            back.deliver(Delivery::Repository(root, RepositoryNews::Space(size.bytes())));
        }
    });
    if queued.is_err() {
        ide_core::diag::report("measuring the worktrees of orders", "the upkeep lane took no more work");
    }
}
