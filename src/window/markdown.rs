//! The Markdown document the format bar of a window tab is about (E195), and the preview that opens with a document.

pub(crate) use ide_ui_editor::markdown::FormatBar;
use ide_ui_editor::markdown::is_markdown;
use objc2::rc::Retained;

use super::{EditorWindow, TabId, WindowController};
use crate::editor::EditorTextView;

/// The Markdown editor the format bar of a tab of `controller` is about: the one in its focused document `focused`, or
/// the one the preview there follows.
pub(crate) fn bar_subject(controller: &WindowController, focused: TabId) -> Option<Retained<EditorTextView>> {
    let editor = controller
        .context()
        .editors()
        .live()
        .into_iter()
        // Tab ids count per window, so an editor of another window may carry the same one.
        .find(|view| {
            crate::editor::tab_of(view) == Some(focused)
                && view.window().is_some_and(|window| controller.tabs().owns(&window))
        });
    editor
        .or_else(|| preview_followed(controller, focused))
        .filter(|view| is_markdown(view))
}

/// The editor the Markdown preview in document `tab` of `controller`'s window follows.
fn preview_followed(controller: &WindowController, tab: TabId) -> Option<Retained<EditorTextView>> {
    let cx = controller.context();
    let serial = ide_ui_preview::editor_of(cx.previews(), controller.handle().id(), tab)?;
    crate::editor::find_editor_in(cx.editor(), serial)
}

/// Shows `bar` for the Markdown editor `subject`, titled with its file's name, or hides it without one.
pub(crate) fn show_bar(bar: &FormatBar, subject: Option<&EditorTextView>) {
    let title = subject
        .and_then(|view| view.document().path().map(crate::editor::display_name))
        .unwrap_or_default();
    bar.show(subject, &title);
}

/// An editor opened `view` at the user's request: a Markdown file gets its preview beside it, if the user wants that.
pub(crate) fn opened(view: &EditorTextView) {
    use ide_core::settings::Settings;
    use ide_ui_settings::keys;
    if is_markdown(view) && Settings::load_user().get(&keys::MARKDOWN_PREVIEW) {
        preview_beside(view);
    }
}

/// Opens the Markdown preview of the document `view` shows beside it, which closes with its editor.
fn preview_beside(view: &EditorTextView) {
    if let Some(controller) = view.controller()
        && view.document().path().is_some()
    {
        ide_ui_preview::open_beside(
            controller.context().previews(),
            controller.handle().id(),
            view.serial(),
            true,
        );
    }
}
