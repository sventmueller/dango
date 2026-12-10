//! The app as the previews reach it: the editors they follow, where they show and how pictures decode; the rest of a
//! workspace they reach through `ide_ui_common::workspace_host`.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;

use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{TabId, TabKind, Tabs, Workspace, WorkspaceId};
use objc2::rc::Retained;
use objc2_app_kit::{NSTextView, NSView};

use crate::State;

/// Who decodes the pictures of a tab, in either case outside the app's own process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pictures {
    /// Quick Look, as Finder shows them.
    QuickLook,
    /// Splat's sandboxed `Decoder.xpc`, which gets the file's bytes.
    Decoder,
}

/// How an app's previews look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Who decodes the pictures of a tab.
    pub pictures: Pictures,
    /// The kind of the tabs that show documents.
    pub document_tab: TabKind,
    /// The point size of editors at which a preview shows splat's own size.
    pub default_font_size: f64,
}

/// What the previews need of the app's editors and tabs.
pub trait Host {
    /// The previews' state in the running app.
    fn state(&self) -> Rc<State>;
    /// How the app's previews look.
    fn style(&self) -> Style;
    /// The text view of `editor`, while it is open.
    fn text_view(&self, editor: EditorSerial) -> Option<Retained<NSTextView>>;
    /// The text of `editor`.
    fn text(&self, editor: EditorSerial) -> Option<ide_document::Text>;
    /// The file of `editor`.
    fn path(&self, editor: EditorSerial) -> Option<PathBuf>;
    /// The point size of the text of `editor`.
    fn font_size(&self, editor: EditorSerial) -> f64;
    /// The byte offset where the first line on screen of `editor` starts.
    fn top_byte(&self, editor: EditorSerial) -> Option<usize>;
    /// The top of the line of `editor` holding `byte`, in its view's coordinates; with `near` for a line beside those
    /// on screen, without laying out all text.
    fn byte_y(&self, editor: EditorSerial, byte: usize, near: bool) -> Option<f64>;
    /// Shows `page`, the preview titled `title`, beside `editor` of `workspace`; its tab when it got one of its own,
    /// which then outlives the editor.
    fn show_beside(
        &self,
        workspace: WorkspaceId,
        editor: EditorSerial,
        title: &str,
        page: Retained<NSView>,
    ) -> Option<TabId>;
    /// Takes away the preview beside `editor`, which has no tab of its own.
    fn hide_beside(&self, editor: EditorSerial) {
        let _ = editor;
    }
    /// The key of the tab that shows the document `path`.
    fn document_key(&self, path: &Path) -> String;
    /// The key of the tab that shows the drawing of the SVG file `path`.
    fn drawing_key(&self, path: &Path) -> String;
    /// Brings the tab of `workspace` that shows `key` to the front, and keeps it unless `preview`; whether there is
    /// one.
    fn select_document(&self, workspace: WorkspaceId, key: &str, preview: bool) -> bool {
        let _ = preview;
        Workspace::new(workspace).select_tab(key)
    }
    /// Adds `view` as a tab of `workspace`, or as its preview tab.
    fn add_document(&self, workspace: WorkspaceId, key: String, title: &str, view: Retained<NSView>, preview: bool) {
        let _ = preview;
        let _ = Workspace::new(workspace).add_tab(self.style().document_tab, Some(key), title, view);
    }
}

static HOST: OnceLock<&'static (dyn Host + Sync)> = OnceLock::new();

/// Makes `host` the app the previews belong to; once, before the first preview opens.
pub fn install(host: &'static (dyn Host + Sync)) {
    let _ = HOST.set(host);
}

#[expect(
    clippy::expect_used,
    reason = "the app installs its host at startup, before any view of this crate exists"
)]
pub(crate) fn host() -> &'static (dyn Host + Sync) {
    *HOST.get().expect("the app installs its host before the first preview")
}

pub(crate) fn state() -> Rc<State> {
    host().state()
}
