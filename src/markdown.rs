//! What the app adds to the editor's Markdown (E59): the File menu's entries, the document the format bar of a window
//! tab is about (E195), and the preview that opens with a document.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

pub(crate) use ide_ui_editor::markdown::*;
#[cfg(feature = "selftest")]
pub(crate) use ide_ui_editor::probe::markdown::{perform, validate};

use crate::editor::EditorTextView;
use crate::window::{TabId, WindowController};

/// The File menu's entries for Markdown documents: the exports and, where Splat is installed, opening it there.
pub(crate) fn file_items(mtm: MainThreadMarker) -> Vec<Retained<NSMenuItem>> {
    vec![export_menu(mtm), open_in_splat_menu_item(mtm)]
}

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
        .or_else(|| crate::preview::editor_of(controller, focused))
        .filter(|view| is_markdown(view))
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
        crate::preview::open_beside(view, true);
    }
}
