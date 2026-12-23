//! What the editor's text view holds, and how one is made over a document.

use std::cell::{Cell, RefCell};

use ide_document::Document;
use ide_document::recovery::RecoveryId;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::{NSTextContainer, NSTextContentStorage, NSTextStorage};
use objc2_foundation::NSSize;

use super::EditorTextView;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{TabId, Workspace, WorkspaceId};

/// What an editor holds beside its text system.
pub struct ViewIvars {
    /// The editors' state it is one of.
    pub(crate) cx: std::rc::Rc<crate::State>,
    pub(crate) document: RefCell<Document>,
    /// Keeps the TextKit 2 text system alive; the view holds it only weakly.
    pub(super) _content: RefCell<Option<Retained<NSTextContentStorage>>>,
    /// Set while the model changes the view's text, so the change is not fed back into the model.
    pub(crate) applying: Cell<bool>,
    /// Whether it is in step with its document.
    pub(super) sync: super::sync::Sync,
    pub(crate) workspace: WorkspaceId,
    pub(crate) tab: Cell<Option<TabId>>,
    pub(crate) font_size: Cell<f64>,
    pub(crate) indent: RefCell<String>,
    /// How it indents and what a save tidies.
    pub(crate) spacing: RefCell<crate::indent::State>,
    /// The lines that wait to be coloured.
    pub(crate) paint: crate::highlight::Paint,
    /// The views around and over the text.
    pub(crate) around: crate::container::Around,
    /// What it knows of its file beside the document.
    pub(crate) file: crate::file::File,
    /// Its language server's diagnostics, colours, popovers and status.
    #[cfg(feature = "lsp")]
    pub(crate) lsp: RefCell<crate::lsp::ViewState>,
    /// Tells editors apart in callbacks from other threads, which cannot hold a view.
    pub(crate) serial: EditorSerial,
    /// Where the text differs from its file's last commit.
    pub(crate) marks: RefCell<crate::changes::Marks>,
    /// The lines edited lately, which wait before showing a diagnostic at their end (E130).
    #[cfg(feature = "lsp")]
    pub(crate) line_edits: RefCell<crate::line_diagnostics::Edits>,
    /// Vim's state while the Vim mode is on (E105).
    pub(crate) vim: RefCell<crate::vim::State>,
    /// The ranges that fold and those folded.
    pub(crate) folds: RefCell<crate::fold::Folds>,
    /// Tree-sitter's parse of the document (E233).
    #[cfg(feature = "syntax")]
    pub(crate) parse: RefCell<crate::structure::Parse>,
    /// The carets beyond the first.
    pub(crate) carets: RefCell<crate::multi::Carets>,
    /// The match the search panel revealed, in UTF-16 offsets, marked in the find colour until the selection moves.
    pub(super) found: RefCell<Option<std::ops::Range<usize>>>,
    /// Text shown that is not in the file.
    #[cfg(feature = "lsp")]
    pub(crate) added: Added,
    /// Who changed which line last (E86).
    #[cfg(feature = "blame")]
    pub(crate) blame: RefCell<crate::blame::State>,
    /// What edit prediction proposes and asks (E92).
    #[cfg(feature = "prediction")]
    pub(crate) predict: RefCell<crate::predict::ViewState>,
    /// The notifications the editor follows, its scroll view's size and scrolling, which end with it.
    pub(crate) watches: RefCell<Vec<crate::util::Observation>>,
    /// The revision and frame size at which TextKit last laid out the whole text.
    pub(crate) laid_out: Cell<Option<(ide_document::Revision, NSSize)>>,
    /// The fragments on screen as TextKit last laid them out (SN-S0).
    pub(crate) viewport: crate::viewport::Cache,
    /// What waits for later.
    pub(crate) due: Due,
    /// The lines edits stay within when it is an excerpt of a review (E368).
    pub(crate) excerpt: crate::excerpt::Held,
}

/// Text an editor shows that is not in the file.
#[cfg(feature = "lsp")]
#[derive(Default)]
pub(crate) struct Added {
    /// Such as inlay hints and blame (E81).
    pub(crate) insets: RefCell<crate::insets::Insets>,
    /// The code lenses above its lines (E372).
    pub(crate) lenses: RefCell<crate::lenses::Lenses>,
    pub(crate) late_insets: crate::late::Late,
    pub(crate) late_lenses: crate::late::Late,
}

/// What an editor does later than when it is asked for.
#[derive(Default)]
pub(crate) struct Due {
    /// Whether what follows a move of the selection after the frame waits to run.
    pub(super) selection: Cell<bool>,
    /// The edits the carets beyond the first have yet to follow.
    pub(crate) carets: crate::late::Late,
    /// Whether the view waits for its next layout pass to take its scroll view's new width (SN-S3).
    pub(crate) width: Cell<bool>,
}

impl EditorTextView {
    /// A text view over `document` with a TextKit 2 text system of its own, whose copy against a crash is `recovery`.
    pub(crate) fn create(
        mtm: MainThreadMarker,
        cx: std::rc::Rc<crate::State>,
        document: Document,
        workspace: WorkspaceId,
        recovery: RecoveryId,
    ) -> Retained<Self> {
        let content = NSTextContentStorage::new();
        let layout = crate::insets::GapLayoutManager::new();
        content.addTextLayoutManager(&layout);
        let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(1.0e7, f64::MAX));
        container.setWidthTracksTextView(false);
        layout.setTextContainer(Some(&container));
        let serial = ide_ui_common::text_view::new_serial();
        let ivars = ViewIvars {
            cx,
            sync: super::sync::Sync::of(&document),
            document: RefCell::new(document),
            _content: RefCell::new(Some(content)),
            applying: Cell::new(false),
            workspace,
            tab: Cell::new(None),
            font_size: Cell::new(13.0),
            indent: RefCell::new("    ".into()),
            spacing: RefCell::new(crate::indent::State::default()),
            paint: crate::highlight::Paint::default(),
            around: crate::container::Around::default(),
            file: crate::file::File::new(recovery),
            #[cfg(feature = "lsp")]
            lsp: RefCell::new(crate::lsp::ViewState::new(serial)),
            serial,
            marks: RefCell::new(crate::changes::Marks::default()),
            #[cfg(feature = "lsp")]
            line_edits: RefCell::new(Default::default()),
            vim: RefCell::new(Default::default()),
            folds: RefCell::new(crate::fold::Folds::default()),
            #[cfg(feature = "syntax")]
            parse: RefCell::new(crate::structure::Parse::default()),
            carets: RefCell::new(crate::multi::Carets::default()),
            found: RefCell::new(None),
            #[cfg(feature = "lsp")]
            added: Added::default(),
            #[cfg(feature = "blame")]
            blame: RefCell::new(crate::blame::State::default()),
            #[cfg(feature = "prediction")]
            predict: RefCell::new(crate::predict::ViewState::default()),
            watches: RefCell::new(Vec::new()),
            laid_out: Cell::new(None),
            viewport: crate::viewport::Cache::default(),
            due: Due::default(),
            excerpt: crate::excerpt::Held::default(),
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        let frame = ide_ui_common::style::START_FRAME;
        // SAFETY: NSTextView's designated initializer with a container of its own text system.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame, textContainer: &*container] };
        if let Some(content) = this.ivars()._content.borrow().as_ref() {
            // SAFETY: The storage holds its delegate weakly, and the view owns the storage, so the delegate lives as long.
            unsafe { content.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        }
        this
    }

    pub(crate) fn storage(&self) -> Option<Retained<NSTextStorage>> {
        // SAFETY: The view keeps its text system alive through `content`; asking for the storage keeps TextKit 2.
        unsafe { self.textStorage() }
    }

    /// Starts following the storage, after the initial text is in.
    pub(crate) fn follow_storage(&self) {
        if let Some(storage) = self.storage() {
            storage.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        crate::long_lines::opened(self);
    }

    /// The editors' state it is one of.
    pub(crate) fn cx(&self) -> &std::rc::Rc<crate::State> {
        &self.ivars().cx
    }

    /// The size of its text in points.
    pub fn font_size(&self) -> f64 {
        self.ivars().font_size.get()
    }

    pub fn document(&self) -> std::cell::Ref<'_, Document> {
        self.ivars().document.borrow()
    }

    /// Its document, for a change that the view shows through `apply_model_changes`.
    pub fn document_mut(&self) -> std::cell::RefMut<'_, Document> {
        self.ivars().document.borrow_mut()
    }

    /// The workspace it is a tab of, while that is open.
    pub fn workspace(&self) -> Option<Workspace> {
        Workspace::open(self.ivars().workspace)
    }

    /// The workspace it is a tab of, open or closed.
    pub fn workspace_id(&self) -> WorkspaceId {
        self.ivars().workspace
    }

    /// The number that tells it apart from every other editor, which callbacks from other threads carry.
    pub fn serial(&self) -> EditorSerial {
        self.ivars().serial
    }
}
