//! The editor's own controls in the status bar below it: Vim's mode, the indentation, edit prediction and dictation.

#[cfg(feature = "dictation")]
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
#[cfg(feature = "dictation")]
use objc2::DefinedClass;
use objc2::MainThreadMarker;

use crate::view::EditorTextView;
use crate::{indent, vim};

/// Adds the controls of the editor's own, such as Vim's mode, the indentation and dictation, to its status bar's
/// `stack`.
pub(crate) fn status_items(mtm: MainThreadMarker, view: &EditorTextView, stack: &objc2_app_kit::NSStackView) {
    vim::status_items(mtm, view, stack);
    indent::status_items(mtm, view, stack);
    #[cfg(feature = "prediction")]
    crate::predict::status_items(mtm, view, stack);
    #[cfg(feature = "dictation")]
    ide_ui_dictation::editor_items(
        &view.cx().neighbours.dictation,
        std::rc::Rc::new(EditorField(view.ivars().workspace)),
        view,
        stack,
    );
}

/// The editor of a workspace as a field that dictation goes into.
#[cfg(feature = "dictation")]
struct EditorField(WorkspaceId);

#[cfg(feature = "dictation")]
impl ide_ui_dictation::DictationField for EditorField {
    /// Never: undo goes through a view's window, so text put into an editor out of view could not be taken back.
    fn is_open(&self) -> bool {
        false
    }

    fn notice(&self, text: &str) -> bool {
        use ide_ui_common::workspace_host::Notices;
        Workspace::open(self.0)
            .inspect(|workspace| workspace.show_notice(text))
            .is_some()
    }
}
