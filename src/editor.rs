//! The editor in the app: `ide-ui-editor` is the editor tab, which reaches the app through `crate::host`.

use std::path::Path;

use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::rc::Retained;
use objc2_app_kit::NSView;

pub(crate) use ide_ui_editor::*;

/// Lines `lines` of `path` in `window` as an editable excerpt for a review among the editors of `cx`, with how tall it
/// stands.
pub(crate) fn excerpt_in(
    cx: &State,
    window: WorkspaceId,
    path: &Path,
    lines: std::ops::Range<usize>,
) -> Option<(Retained<NSView>, f64)> {
    let size = ide_core::settings::Settings::load_user().get(&ide_core::settings::keys::FONT_SIZE);
    excerpt(cx, &Workspace::new(window), path, lines, size).map(|e| (e.view, e.height))
}
