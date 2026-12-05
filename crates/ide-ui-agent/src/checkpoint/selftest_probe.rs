//! What the self-test does with the parts of `checkpoint.rs`, kept out of its production code: the checkpoint before a
//! prompt, the end of its turn and the rewind of the code, through the folder's store as an agent tab takes them, for
//! a remote workspace whose server has no agent the self-test could run (phase 16 stage 7a).

use std::path::Path;

use ide_git::{Checkpoint, Restore, RestoreOptions};
use ide_ui_common::util::main_soon;
use ide_ui_common::workspace_host::WorkspaceId;

use super::store_for;

/// Takes a checkpoint of `folder` for the thread `thread` with the unsaved texts of the editors below it, as before a
/// prompt; `done` hears it on a worker thread, `None` when it failed. On the main thread.
pub fn checkpoint_folder(folder: &Path, thread: &str, done: impl FnOnce(Option<Checkpoint>) + Send + 'static) {
    let buffers = crate::host::host().unsaved_buffers(folder);
    store_for(&crate::host::state(), folder).create(thread.to_string(), "self-test prompt".to_string(), buffers, done);
}

/// Records the end of the turn `checkpoint` started in `folder`; `done` hears the finished checkpoint on a worker
/// thread, and nothing when it failed. On the main thread.
pub fn finish_folder_checkpoint(folder: &Path, checkpoint: Checkpoint, done: impl FnOnce(Checkpoint) + Send + 'static) {
    store_for(&crate::host::state(), folder).finish(checkpoint, done);
}

/// Rewinds the code of `folder` to `checkpoint` as the rewind menu does, the unsaved texts it held going back into the
/// editors of `workspace`; `done` hears the outcome on the main thread after that. On the main thread.
pub fn rewind_folder(
    folder: &Path,
    workspace: WorkspaceId,
    checkpoint: Checkpoint,
    done: impl FnOnce(Result<Restore, String>) + Send + 'static,
) {
    store_for(&crate::host::state(), folder).restore(checkpoint, RestoreOptions::default(), move |outcome| {
        main_soon(move || {
            if let Ok(Restore::Restored(restored)) = &outcome {
                crate::host::host().take_back_buffers(workspace, restored.buffers.clone());
            }
            done(outcome.map_err(|error| ide_core::explain::Explain::explain(&error)));
        });
    });
}

/// Deletes every checkpoint of `thread` in `folder`; `done` hears how many on a worker thread. On the main thread.
pub fn forget_folder_checkpoints(
    folder: &Path,
    thread: &str,
    done: impl FnOnce(Result<usize, String>) + Send + 'static,
) {
    store_for(&crate::host::state(), folder).delete_thread(thread.to_string(), done);
}
