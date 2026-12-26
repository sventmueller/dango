//! An open Markdown preview and what it keeps, and all of them.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use ide_ui_common::back::{Back, Home};
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{TabId, WorkspaceId};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSObjectProtocol;
use splat_preview::layout::Layout;
use splat_preview::map::Index;
use splat_render::Viewer;
use splat_render::images::ImageStore;
use splat_render::js::{Key, Owner};

use crate::page::Views;

/// The open Markdown previews of all workspaces.
pub struct State {
    pub(crate) home: Home<State>,
    pub(crate) open: RefCell<Vec<Rc<Preview>>>,
    pub(crate) next_key: Cell<u64>,
    pub(crate) looking: Cell<bool>,
}

impl Default for State {
    fn default() -> Self {
        State {
            home: Home::default(),
            open: RefCell::default(),
            next_key: Cell::new(1),
            looking: Cell::default(),
        }
    }
}

/// The way back to the preview `key` while it is open, for its views and for work whose answer comes later.
#[derive(Clone)]
pub(crate) struct Way {
    pub(crate) previews: Back<State>,
    pub(crate) key: u64,
}

impl Way {
    pub(crate) fn with(&self, f: impl FnOnce(&Rc<Preview>)) {
        self.previews.with(|previews| {
            let preview = previews.open.borrow().iter().find(|p| p.key == self.key).cloned();
            if let Some(preview) = preview {
                f(&preview);
            }
        });
    }
}

/// What the preview shows now.
#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) layout: Option<Layout>,
    pub(crate) index: Index,
    pub(crate) keys: Vec<Key>,
    pub(crate) macros: Arc<str>,
    pub(crate) dark: bool,
    /// The addresses of the pictures from the web the document names.
    pub(crate) web: Vec<String>,
}

/// What a block renders with besides itself: a block of the same key renders alike while this stays the same.
pub(crate) struct Look {
    pub(crate) dark: bool,
    pub(crate) macros: Arc<str>,
    pub(crate) width: f64,
    pub(crate) web: bool,
    pub(crate) zoom: f64,
}

impl PartialEq for Look {
    /// A width that changed less than the page lays pictures out anew for, as when a scroller shows, is the same.
    fn eq(&self, other: &Look) -> bool {
        self.dark == other.dark
            && self.macros == other.macros
            && (self.width - other.width).abs() < crate::page::WIDTH_STEP
            && self.web == other.web
            && self.zoom.to_bits() == other.zoom.to_bits()
    }
}

pub(crate) struct Preview {
    pub(crate) key: u64,
    pub(crate) way: Way,
    pub(crate) mtm: MainThreadMarker,
    pub(crate) workspace: WorkspaceId,
    pub(crate) editor: Cell<EditorSerial>,
    pub(crate) path: PathBuf,
    pub(crate) views: Views,
    /// The tab it has to itself, if the app gave it one.
    pub(crate) tab: Cell<Option<TabId>>,
    pub(crate) text: RefCell<ide_document::Text>,
    pub(crate) images: RefCell<ImageStore>,
    pub(crate) viewer: OnceCell<Rc<dyn Viewer>>,
    pub(crate) owner: Cell<Option<Owner>>,
    pub(crate) shown: RefCell<Shown>,
    /// What the whole text was last rendered with, which the blocks set since were rendered with too.
    pub(crate) painted: RefCell<Option<Look>>,
    /// Counts the changes of the text; a layout of an older one does not replace that of a newer one.
    pub(crate) edits: Cell<u64>,
    pub(crate) laid_out: Cell<u64>,
    pub(crate) last_edit: Cell<Instant>,
    pub(crate) requested: RefCell<Option<Vec<Key>>>,
    pub(crate) render_due: Cell<bool>,
    /// The user asked for the pictures from the web of this document although its folder is not trusted.
    pub(crate) web_allowed: Cell<bool>,
    /// How much larger than splat's own size the text shows: as much as its editor's text is than the default.
    pub(crate) zoom: Cell<f64>,
    pub(crate) closed: Cell<bool>,
    /// It opened with its document and closes with its editor.
    pub(crate) automatic: bool,
    pub(crate) sync: Following,
    pub(crate) links: crate::links::LinkTargets,
}

/// How a preview and its editor scroll together.
#[derive(Default)]
pub(crate) struct Following {
    /// The source offset at the top of the preview, which a new text keeps in place when the editor is not on screen.
    pub(crate) top: Cell<Option<usize>>,
    /// Set while one side scrolls the other, so the other's answer does not scroll back.
    pub(crate) moving: Cell<bool>,
    pub(crate) observers: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
    /// The editor whose scrolling the preview follows.
    pub(crate) follows: Cell<Option<EditorSerial>>,
    /// Which side scrolled since the other last followed: the editor, the preview.
    pub(crate) due: Cell<(bool, bool)>,
}

impl Preview {
    pub(crate) fn automatic(&self) -> bool {
        self.automatic
    }

    pub(crate) fn tab(&self) -> Option<TabId> {
        self.tab.get()
    }

    pub(crate) fn set_tab(&self, id: Option<TabId>) {
        self.tab.set(id);
    }

    pub(crate) fn workspace(&self) -> WorkspaceId {
        self.workspace
    }

    /// The editor it follows, which may be gone.
    pub(crate) fn editor(&self) -> EditorSerial {
        self.editor.get()
    }

    pub(crate) fn follow(&self, editor: EditorSerial) {
        self.editor.set(editor);
    }

    pub(crate) fn images(&self) -> &RefCell<ImageStore> {
        &self.images
    }
}
