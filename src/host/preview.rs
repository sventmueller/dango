//! The app as the previews' host.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_preview::{Pictures, State, Style};
use objc2::rc::Retained;
use objc2_app_kit::{NSTextView, NSView};

use crate::editor::EditorTextView;
use crate::preview::{DRAWING, beside};
use crate::window::{Back, TabId, TabKind, WindowController};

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
            tab = Some(controller.tabs().add(TabKind::Preview, None, title, page));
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
        let Some(id) = controller.tabs().with_key(key) else {
            return false;
        };
        if !preview {
            controller.tabs().keep(id);
        }
        controller.tabs().select(id);
        true
    }

    fn add_document(&self, workspace: WorkspaceId, key: String, title: &str, view: Retained<NSView>, preview: bool) {
        let Some(controller) = self.window(workspace) else {
            return;
        };
        if preview {
            controller.tabs().add_preview(TabKind::Preview, Some(key), title, view);
        } else {
            controller.tabs().add(TabKind::Preview, Some(key), title, view);
        }
    }
}
