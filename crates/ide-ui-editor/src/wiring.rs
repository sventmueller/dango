//! How the parts of an editor hear of each other: what follows its text and in which order they are registered, and what
//! a part below asks of those above it through [`Parts`].

use std::path::Path;

use ide_ui_common::workspace_host::Tabs;
use objc2::DefinedClass;

use crate::followers::Turn;
use crate::held::writes::Manner;
use crate::view::{EditorTextView, Extra, Follower, Parts};

pub(crate) const PARTS: &dyn Parts = &Wiring;

struct Wiring;

impl Parts for Wiring {
    fn followers(&self) -> &'static [Follower] {
        FOLLOWERS
    }

    fn extras(&self) -> &'static [&'static dyn Extra] {
        #[cfg(feature = "lsp")]
        return crate::extras::EXTRAS;
        #[cfg(not(feature = "lsp"))]
        &[]
    }

    fn text_replaced(&self, view: &EditorTextView) {
        crate::multi::clear(view);
        crate::fold::unfold_all(view);
    }

    fn model_changes(&self, view: &EditorTextView) {
        crate::vim::before_model_change(view);
    }

    fn redraw_columns(&self, view: &EditorTextView) {
        crate::ruler::fit(view, true);
        for extra in self.extras() {
            extra.redraw_columns(view);
        }
    }

    #[cfg(feature = "blame")]
    fn marks_changed(&self, view: &EditorTextView) {
        crate::blame::marks_changed(view);
    }

    #[cfg(feature = "syntax")]
    fn objects_found(&self, view: &EditorTextView) {
        crate::vim::objects_found(view);
    }

    #[cfg(feature = "syntax")]
    fn recoloured(&self, view: &EditorTextView, lines: &[std::ops::Range<usize>]) {
        if !lines.is_empty() {
            crate::highlight::recoloured(view, lines);
            for extra in self.extras() {
                extra.recoloured(view);
            }
        }
    }

    #[cfg(feature = "syntax")]
    fn outline_moved(&self, view: &EditorTextView) {
        for extra in self.extras() {
            extra.outline_moved(view);
        }
    }

    fn saved(&self, view: &EditorTextView, new_path: Option<&Path>, manner: Manner) {
        saved(view, new_path, manner);
    }

    fn changed_on_disk(&self, view: &EditorTextView) {
        crate::on_disk::look(view.cx(), view, crate::held::shared::Look::Changed);
    }

    fn writes_ended(&self, view: &EditorTextView) {
        crate::on_disk::written(view.cx(), view);
    }

    #[cfg(not(feature = "lsp"))]
    fn status_items(&self, view: &EditorTextView, stack: &objc2_app_kit::NSStackView) {
        crate::controls::status_items(objc2::MainThreadOnly::mtm(view), view, stack);
    }
}

/// Everything that follows the text of an editor.
const FOLLOWERS: &[Follower] = &[
    crate::highlight::LINES,
    crate::fold::FOLDED,
    #[cfg(feature = "syntax")]
    crate::structure::EDITED,
    crate::multi::CARETS,
    #[cfg(feature = "lsp")]
    crate::insets::PLACED,
    crate::changes::STALE,
    #[cfg(feature = "lsp")]
    crate::lenses::PLACED,
    crate::bounds::BOUNDS,
    #[cfg(feature = "lsp")]
    SERVERS,
    #[cfg(feature = "prediction")]
    crate::predict::PROPOSAL,
    #[cfg(feature = "rewrite")]
    crate::rewrite::PASSAGE,
    TOOLS,
    READERS,
    crate::vim::COPY,
    crate::highlight::COLOURS,
    #[cfg(feature = "syntax")]
    crate::structure::PARSE,
    crate::recovery::CRASH_COPY,
    crate::auto_save::RESTS,
    crate::conflict::MARKERS,
    crate::changes::MARKS,
    #[cfg(feature = "sticky")]
    crate::sticky::HEADERS,
    #[cfg(feature = "lsp")]
    crate::line_diagnostics::LINE_ENDS,
    #[cfg(feature = "blame")]
    crate::blame::LINE_END,
    crate::long_lines::WRAP,
    crate::file::DIRTY,
    crate::whitespace::MARKS,
    #[cfg(feature = "minimap")]
    crate::minimap::MAP,
    crate::ruler::NUMBERS,
    crate::fold::LAYOUT,
];

/// The language servers take each edit, and the whole text after a restart.
#[cfg(feature = "lsp")]
const SERVERS: Follower = Follower::each(
    ide_core::signpost::name!("edit: notify"),
    Turn::Announce,
    |view, change| {
        crate::lsp::changed(view, change);
    },
)
.restarting(|view| {
    crate::lsp::opened(view);
});

/// The app's tools beside the editor, such as the debugger's breakpoints, take each edit.
const TOOLS: Follower = Follower::each(
    ide_core::signpost::name!("edit: tools"),
    Turn::Announce,
    |view, change| crate::host::tools().changed(view, change),
);

/// A preview and a project search that show unsaved text hear of it.
const READERS: Follower = Follower::once(ide_core::signpost::name!("edit: readers"), Turn::Announce, |view, _| {
    crate::host::edited(view)
})
.restarting(crate::host::edited);

fn saved(view: &EditorTextView, new_path: Option<&Path>, manner: Manner) {
    crate::file::update_dirty(view);
    crate::recovery::saved(view.cx(), view);
    crate::conflict::saved(view);
    crate::encoding::saved(view);
    if let (Some(path), Some(workspace)) = (new_path, view.workspace()) {
        if let Some(tab) = view.ivars().tab.get() {
            workspace.set_tab_title(tab, &crate::editors::tab_title(path));
            workspace.rekey_tab(tab, Some(crate::editors::tab_key(path)));
        }
        let language = ide_document::syntax::Language::detect(Some(path), "");
        view.document_mut().set_language(language);
        crate::highlight::recolor_all(view);
        for extra in view.parts().extras() {
            extra.language_changed(view);
            extra.opened(view);
        }
        crate::indent::configure(view);
        crate::changes::reload(view, true);
        crate::markdown::refresh_bar(view);
    }
    for extra in view.parts().extras() {
        extra.saved(view, manner);
    }
    crate::excerpt_scroll::saved(view);
    if let (Some(path), Some(workspace)) = (view.document().path().map(Path::to_path_buf), view.workspace()) {
        crate::host::events_host().saved(workspace.id(), &path, new_path.is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::followers::restarting;

    #[test]
    fn every_copy_of_the_text_in_an_editor_starts_anew_and_the_layout_comes_last() {
        for follower in FOLLOWERS.iter().filter(|follower| follower.turn() == Turn::Mirror) {
            assert!(follower.restarts(), "{follower:?} would keep the old text");
        }
        let last = restarting(FOLLOWERS).last().unwrap();
        assert_eq!(format!("{last:?}"), format!("{:?}", crate::fold::LAYOUT));
    }
}
