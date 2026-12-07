//! The previews in the app (E1, Phase 9): `ide-ui-preview` shows the documents, its host opens a Markdown preview in a
//! companion pane of its editor (E145) and HTML files in the browser tab beside it.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_preview::{Pictures, State, Style};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSTextView, NSView};
use objc2_foundation::NSURL;

#[cfg(feature = "selftest")]
pub(crate) use ide_ui_preview::selftest as seen;
pub(crate) use ide_ui_preview::{is_document, is_markdown, start};

use crate::context::AppContext;
use crate::editor::{EditorTextView, EditorWindow};
use crate::leitstand::Back;
use crate::util::ns;
use crate::window::{TabId, TabKind, WindowController};

/// What starts the key of a drawing's tab, before its file's path.
const DRAWING: &str = "preview:";

/// A picture, PDF or other document the preview shows in a tab of its own, as the layout keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptDocument {
    pub(crate) path: PathBuf,
}

impl ide_core::layout::Kind for KeptDocument {
    const NAME: &'static str = "document";
}

/// The drawing of an SVG file, as the layout keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptDrawing {
    pub(crate) path: PathBuf,
}

impl ide_core::layout::Kind for KeptDrawing {
    const NAME: &'static str = "drawing";
}

/// How the preview tab with the key `key` opens again; none for a Markdown preview, which opens with its editor.
pub(crate) fn kept(key: &str) -> Option<ide_core::layout::Tab> {
    match key.strip_prefix(DRAWING) {
        Some(path) => ide_core::layout::Tab::new(&KeptDrawing { path: path.into() }),
        None if is_document(Path::new(key)) => ide_core::layout::Tab::new(&KeptDocument { path: key.into() }),
        None => None,
    }
}

/// Opens `tab` again if it is a document's or a drawing's whose file is still there; none for another kind.
pub(crate) fn reopen(controller: &WindowController, tab: &ide_core::layout::Tab) -> Option<bool> {
    if let Some(KeptDocument { path }) = tab.read() {
        return Some(path.is_file() && open_document(controller, &path, false));
    }
    let KeptDrawing { path } = tab.read()?;
    if path.is_file() {
        ide_ui_preview::open_drawing(controller.handle().id(), &path);
    }
    Some(path.is_file())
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

/// The editor the Markdown preview in the document `tab` of `controller` follows.
pub(crate) fn editor_of(controller: &WindowController, tab: TabId) -> Option<Retained<EditorTextView>> {
    let cx = controller.context();
    let serial = ide_ui_preview::editor_of(cx.previews(), controller.handle().id(), tab)?;
    crate::editor::find_editor_in(cx.editor(), serial)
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
fn beside(controller: &WindowController, editor_tab: Option<TabId>, open: impl FnOnce()) {
    match editor_tab {
        Some(tab) => controller.open_companion(tab, open),
        None => open(),
    }
}

/// The text of `editor`, an editor of `cx`, changed: the previews that follow it lay it out again.
pub(crate) fn edited(cx: &AppContext, editor: EditorSerial) {
    ide_ui_preview::edited(cx.previews(), editor);
}

/// The tab `id` of `controller` is about to close.
pub(crate) fn closing(controller: &WindowController, id: TabId) {
    ide_ui_preview::tab_closing(controller.context().previews(), controller.handle().id(), id);
}

/// Shows the open previews of `cx` as large as editors at `font_size` points.
pub(crate) fn font_size_changed(cx: &AppContext, font_size: f64) {
    ide_ui_preview::font_size_changed(cx.previews(), font_size);
}

/// The previews' host, which holds the way back to the app context, so the previews look nothing up (E143).
pub(crate) struct PreviewHost(Back);

impl PreviewHost {
    /// Installs the host once the app context exists, before any window opens.
    pub(crate) fn install(back: Back) {
        ide_ui_preview::install(Box::leak(Box::new(PreviewHost(back))));
    }

    fn editor(&self, serial: EditorSerial) -> Option<Retained<EditorTextView>> {
        self.0.with(|cx| crate::editor::find_editor_in(cx.editor(), serial))?
    }

    fn window(&self, workspace: WorkspaceId) -> Option<Retained<WindowController>> {
        self.0.with(|cx| cx.windows().get(window_of(workspace).get()))?
    }
}

impl ide_ui_preview::Host for PreviewHost {
    fn state(&self) -> Rc<State> {
        self.0.with(|cx| cx.previews().clone()).unwrap_or_default()
    }

    fn style(&self) -> Style {
        Style {
            pictures: Pictures::QuickLook,
            document_tab: TabKind::Preview,
            default_font_size: ide_core::settings::keys::FONT_SIZE.default_value(),
        }
    }

    fn text_view(&self, editor: EditorSerial) -> Option<Retained<NSTextView>> {
        Some(Retained::into_super(self.editor(editor)?))
    }

    fn text(&self, editor: EditorSerial) -> Option<ide_document::Text> {
        Some(self.editor(editor)?.document().text().clone())
    }

    fn path(&self, editor: EditorSerial) -> Option<PathBuf> {
        self.editor(editor)?.document().path().map(Path::to_path_buf)
    }

    fn font_size(&self, editor: EditorSerial) -> f64 {
        self.editor(editor).map_or_else(
            || ide_core::settings::keys::FONT_SIZE.default_value(),
            |view| view.font_size(),
        )
    }

    fn top_byte(&self, editor: EditorSerial) -> Option<usize> {
        crate::editor::top_byte(&*self.editor(editor)?)
    }

    fn byte_y(&self, editor: EditorSerial, byte: usize, near: bool) -> Option<f64> {
        let view = self.editor(editor)?;
        if near {
            crate::editor::byte_y_near(&view, byte)
        } else {
            crate::editor::byte_y(&view, byte)
        }
    }

    fn show_beside(
        &self,
        workspace: WorkspaceId,
        editor: EditorSerial,
        title: &str,
        page: Retained<NSView>,
    ) -> Option<TabId> {
        let controller = self.window(workspace)?;
        let editor_tab = self.editor(editor).and_then(|view| crate::editor::tab_of(&view));
        let mut tab = None;
        beside(&controller, editor_tab, || {
            tab = Some(controller.add_tab(TabKind::Preview, None, title, page));
        });
        tab
    }

    fn document_key(&self, path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    fn drawing_key(&self, path: &Path) -> String {
        format!("{DRAWING}{}", path.display())
    }

    fn select_document(&self, workspace: WorkspaceId, key: &str, preview: bool) -> bool {
        let Some(controller) = self.window(workspace) else {
            return false;
        };
        let Some(id) = controller.tab_with_key(key) else {
            return false;
        };
        if !preview {
            controller.keep_tab(id);
        }
        controller.select_tab_by_id(id);
        true
    }

    fn add_document(&self, workspace: WorkspaceId, key: String, title: &str, view: Retained<NSView>, preview: bool) {
        let Some(controller) = self.window(workspace) else {
            return;
        };
        if preview {
            controller.add_preview_tab(TabKind::Preview, Some(key), title, view);
        } else {
            controller.add_tab(TabKind::Preview, Some(key), title, view);
        }
    }
}
