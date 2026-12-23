//! The previews in the app (E1, Phase 9): `ide-ui-preview` shows the documents, its host opens a Markdown preview in a
//! companion pane of its editor (E145) and HTML files in the browser tab beside it.

use std::path::{Path, PathBuf};

use ide_ui_common::disk::file_gone;
use ide_ui_common::text_view::EditorSerial;
use objc2::runtime::Sel;
use objc2::sel;
use objc2_foundation::NSURL;

pub(crate) use ide_ui_preview::{is_document, is_markdown, start};

use crate::editor::EditorTextView;
use crate::util::ns;
use crate::window::AppContext;
use crate::window::EditorWindow;
use crate::window::{TabId, WindowController};

/// What starts the key of a drawing's tab, before its file's path.
pub(crate) const DRAWING: &str = "preview:";

/// A picture, PDF or other document the preview shows in a tab of its own, as the layout keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptDocument {
    pub(crate) path: PathBuf,
}

impl ide_layout::Kind for KeptDocument {
    const NAME: &'static str = "document";
}

/// The drawing of an SVG file, as the layout keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptDrawing {
    pub(crate) path: PathBuf,
}

impl ide_layout::Kind for KeptDrawing {
    const NAME: &'static str = "drawing";
}

/// How the preview tab with the key `key` opens again; none for a Markdown preview, which opens with its editor.
pub(crate) fn kept(key: &str) -> Option<ide_layout::Tab> {
    match key.strip_prefix(DRAWING) {
        Some(path) => ide_layout::Tab::new(&KeptDrawing { path: path.into() }),
        None if is_document(Path::new(key)) => ide_layout::Tab::new(&KeptDocument { path: key.into() }),
        None => None,
    }
}

/// Opens `tab` again if it is a document's or a drawing's whose file is still there; none for another kind.
pub(crate) fn reopen(controller: &WindowController, tab: &ide_layout::Tab) -> Option<bool> {
    if let Some(KeptDocument { path }) = tab.read() {
        return Some(!file_gone(&path) && open_document(controller, &path, false));
    }
    let KeptDrawing { path } = tab.read()?;
    let there = !file_gone(&path);
    if there {
        ide_ui_preview::open_drawing(controller.handle().id(), &path);
    }
    Some(there)
}

/// Opens `path` in a tab of `controller` that shows it, or in the preview tab; `false` for a file an editor takes.
pub(crate) fn open_document(controller: &WindowController, path: &Path, preview: bool) -> bool {
    ide_ui_preview::open_document(controller.handle().id(), path, preview)
}

/// Opens the drawing of the SVG file `path` in a tab of its own.
#[cfg(feature = "selftest")]
pub(crate) fn open_drawing(controller: &WindowController, path: &Path) {
    ide_ui_preview::open_drawing(controller.handle().id(), path);
}

/// Whether the menu offers a preview of the document `view` shows.
pub(crate) fn validate(view: &EditorTextView, action: Option<Sel>) -> Option<bool> {
    (action == Some(sel!(ideShowPreview:))).then(|| {
        view.document()
            .path()
            .is_some_and(|path| is_markdown(path) || ide_ui_preview::is_html(path))
    })
}

/// Opens the preview of the document `view` shows beside it in its tab, or closes the Markdown preview it has:
/// Markdown rendered, an HTML file in a browser. The keyboard focus stays in the editor.
pub(crate) fn toggle_beside(view: &EditorTextView) {
    if !close_beside(view, false) {
        open_beside(view, false);
    }
    if let Some(window) = view.window() {
        window.makeFirstResponder(Some(view));
    }
}

/// Opens the preview of the document `view` shows beside it unless one is open; `automatic` for one that opened with
/// the document and closes with its editor.
pub(crate) fn open_beside(view: &EditorTextView, automatic: bool) {
    let Some(controller) = view.controller() else { return };
    let Some(path) = view.document().path().map(Path::to_path_buf) else {
        return;
    };
    if ide_ui_preview::is_html(&path) {
        open_html(&controller, &path, crate::editor::tab_of(view));
    } else {
        ide_ui_preview::open_beside(
            controller.context().previews(),
            controller.handle().id(),
            view.serial(),
            automatic,
        );
    }
}

/// Closes the Markdown preview that follows `view`, or with `automatic` only one that opened by itself; whether one
/// closed.
pub(crate) fn close_beside(view: &EditorTextView, automatic: bool) -> bool {
    view.controller().is_some_and(|controller| {
        ide_ui_preview::close_beside(
            controller.context().previews(),
            controller.handle().id(),
            view.serial(),
            automatic,
        )
    })
}

/// Whether the Markdown preview that follows `view` in the window of `controller` is open.
pub(crate) fn is_beside(controller: &WindowController, view: &EditorTextView) -> bool {
    ide_ui_preview::is_beside(controller.context().previews(), controller.handle().id(), view.serial())
}

/// Opens an HTML file in a browser beside the editor; the browser shows only files of the window's folder.
fn open_html(controller: &WindowController, path: &Path, editor_tab: Option<TabId>) {
    let Some(url) = NSURL::fileURLWithPath(&ns(&path.to_string_lossy())).absoluteString() else {
        return;
    };
    beside(controller, editor_tab, || {
        crate::browser::open_tab(controller, Some(&url.to_string()))
    });
}

/// Runs `open` in a pane beside the editor's, which follows the editor (E145), or where documents open by default for
/// an editor not in a tab yet.
pub(crate) fn beside(controller: &WindowController, editor_tab: Option<TabId>, open: impl FnOnce()) {
    match editor_tab {
        Some(tab) => controller.tabs().open_companion(tab, open),
        None => open(),
    }
}

/// The text of `editor`, an editor of `cx`, changed: the previews that follow it lay it out again.
pub(crate) fn edited(cx: &AppContext, editor: EditorSerial) {
    ide_ui_preview::edited(cx.previews(), editor);
}

/// Shows the open previews of `cx` as large as editors at `font_size` points.
pub(crate) fn font_size_changed(cx: &AppContext, font_size: f64) {
    ide_ui_preview::font_size_changed(cx.previews(), font_size);
}
