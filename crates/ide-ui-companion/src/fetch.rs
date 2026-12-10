//! What the iPhone fetches from this Mac on demand (E248): each [`Want`] goes to the module that knows its kind.

use ide_companion::Want;

use super::answer::Answer;
use crate::State;

/// Answers `want` with the detail it names.
pub(super) fn fetch(cx: &State, prefix: &str, want: &Want, answer: Answer) {
    match want {
        #[cfg(feature = "checkpoints")]
        Want::Changes { session } => super::changes::changes(cx, prefix, session, answer),
        #[cfg(feature = "checkpoints")]
        Want::CheckpointDiff {
            session,
            checkpoint,
            file,
        } => super::changes::diff(cx, prefix, session, checkpoint, file, answer),
        Want::Git { workspace } => super::git::status(cx, prefix, workspace, answer),
        Want::WorkingDiff { workspace, file } => super::git::diff(cx, prefix, workspace, file, answer),
        Want::Terminal { session } => super::terminal::tail(cx, prefix, session, answer),
        Want::Folder { workspace, path } => super::files::folder(cx, prefix, workspace, path, answer),
        Want::File { workspace, path } => super::files::file(cx, prefix, workspace, path, answer),
        Want::Preview { workspace, path } => super::files::preview(cx, prefix, workspace, path, answer),
        other => crate::host().fetch(prefix, other, answer),
    }
}
