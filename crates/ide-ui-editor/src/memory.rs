//! What the editors hold, for the app's account of its memory, and what an editor out of view gives up under memory
//! pressure (E315): the layout records it reads again for the lines in view as it draws next. The document, its
//! unsaved text, the selection, folds, undo and the parse stay.

use ide_core::memory::held::{Kind, Part};
use objc2::DefinedClass;
use objc2::rc::Retained;

use crate::view::{EditorTextView, State};

/// The parts every open editor holds: its document's text, its text system's copy and the committed text where that
/// is not the saved text, and the layout records it keeps.
pub fn held(state: &State) -> Vec<Part> {
    let mut parts = Vec::new();
    for view in state.editors().live() {
        let text = view.document().text().rope().len_bytes();
        let storage = view.storage().map_or(0, |storage| storage.length() * 2);
        parts.push(Part::own(Kind::Editors, text + storage + crate::changes::held(&view)));
        let layout = view.ivars().viewport.held();
        #[cfg(feature = "minimap")]
        let layout = layout + crate::minimap::held_lines(&view);
        parts.push(Part::own(Kind::Layout, layout));
    }
    parts
}

pub fn editors(state: &State) -> Vec<Retained<EditorTextView>> {
    state.editors().live()
}

/// Whether `view` shows: not hidden, in the tab in front of a window that is not minimised.
pub fn seen(view: &EditorTextView) -> bool {
    !ide_ui_common::panel::out_of_view(view)
        && view
            .window()
            .is_some_and(|window| ide_ui_common::util::window_in_front(&window))
}

/// Lets `view` go of the layout records it reads again as it draws next, if it is out of view.
pub fn relieve(view: &EditorTextView) {
    if seen(view) {
        return;
    }
    release_layout(view);
}

fn release_layout(view: &EditorTextView) {
    view.ivars().viewport.forget();
    #[cfg(feature = "minimap")]
    crate::minimap::release_lines(view);
}

/// Lets go of what a closing editor keeps beside its document, which nothing shows again even while something still
/// holds the view: the committed text and its hunks, the layout records and the minimap's lines.
pub(crate) fn closed(view: &EditorTextView) {
    crate::changes::release(view);
    release_layout(view);
}
