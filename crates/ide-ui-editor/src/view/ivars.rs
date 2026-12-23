//! What the editor's text view holds, and how one is made over a document.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use ide_document::Document;
use ide_document::recovery::RecoveryId;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, msg_send};
use objc2_app_kit::{NSTextContainer, NSTextContentStorage, NSTextStorage};
use objc2_foundation::NSSize;

use super::{EditorTextView, Parts};
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{TabId, Workspace, WorkspaceId};

/// What an editor holds beside its text system.
pub struct ViewIvars {
    /// The editors' state it is one of.
    pub(crate) cx: std::rc::Rc<super::State>,
    /// The parts above it, for what AppKit does not ask them itself.
    pub(super) parts: &'static dyn Parts,
    pub(crate) document: RefCell<Document>,
    /// Keeps the TextKit 2 text system alive; the view holds it only weakly.
    pub(crate) _content: RefCell<Option<Retained<NSTextContentStorage>>>,
    /// Set while the model changes the view's text, so the change is not fed back into the model.
    pub(crate) applying: Cell<bool>,
    /// Whether it is in step with its document.
    pub(crate) sync: super::sync::Sync,
    pub(crate) workspace: WorkspaceId,
    pub(crate) tab: Cell<Option<TabId>>,
    pub(crate) font_size: Cell<f64>,
    pub(crate) indent: RefCell<String>,
    /// How it indents and what a save tidies.
    pub(crate) spacing: RefCell<crate::held::indent::State>,
    /// The lines that wait to be coloured.
    pub(crate) paint: crate::held::paint::Paint,
    /// The views around and over the text.
    pub(crate) around: super::around::Around,
    /// What it knows of its file beside the document.
    pub(crate) file: super::file::File,
    /// Its language server's diagnostics, colours, popovers and status.
    #[cfg(feature = "lsp")]
    pub(crate) lsp: RefCell<ide_ui_lsp::ViewState>,
    /// Tells editors apart in callbacks from other threads, which cannot hold a view.
    pub(crate) serial: EditorSerial,
    /// Where the text differs from its file's last commit.
    pub(crate) marks: RefCell<crate::held::changes::Marks>,
    /// Vim's state while the Vim mode is on (E105).
    pub(crate) vim: RefCell<crate::held::vim::State>,
    /// The ranges that fold and those folded.
    pub(crate) folds: RefCell<crate::held::folds::Folds>,
    /// Tree-sitter's parse of the document (E233).
    #[cfg(feature = "syntax")]
    pub(crate) parse: RefCell<crate::held::structure::Parse>,
    /// The carets beyond the first.
    pub(crate) carets: RefCell<crate::held::carets::Carets>,
    /// The match the search panel revealed, in UTF-16 offsets, marked in the find colour until the selection moves.
    pub(crate) found: RefCell<Option<std::ops::Range<usize>>>,
    /// Text shown that is not in the file.
    #[cfg(feature = "lsp")]
    pub(crate) added: Added,
    /// Who changed which line last (E86).
    #[cfg(feature = "blame")]
    pub(crate) blame: RefCell<crate::held::blame::State>,
    /// What edit prediction proposes and asks (E92).
    #[cfg(feature = "prediction")]
    pub(crate) predict: RefCell<crate::prediction::ViewState>,
    /// The notifications the editor follows, its scroll view's size and scrolling, which end with it.
    pub(crate) watches: RefCell<Vec<crate::util::Observation>>,
    /// The revision and frame size at which TextKit last laid out the whole text.
    pub(crate) laid_out: Cell<Option<(ide_document::Revision, NSSize)>>,
    /// The fragments on screen as TextKit last laid them out (SN-S0).
    pub(crate) viewport: crate::held::viewport::Cache,
    /// What waits for later.
    pub(crate) due: Due,
    /// The lines edits stay within when it is an excerpt of a review (E368).
    pub(crate) excerpt: crate::held::excerpt::Held,
}

/// Text an editor shows that is not in the file.
#[cfg(feature = "lsp")]
#[derive(Default)]
pub(crate) struct Added {
    /// Such as inlay hints and blame (E81).
    pub(crate) insets: RefCell<super::insets::Insets>,
    /// The code lenses above its lines (E372).
    pub(crate) lenses: RefCell<crate::held::lenses::Lenses>,
    pub(crate) late_insets: crate::late::Late,
    pub(crate) late_lenses: crate::late::Late,
}

/// What an editor does later than when it is asked for.
#[derive(Default)]
pub(crate) struct Due {
    /// Whether what follows a move of the selection after the frame waits to run.
    pub(crate) selection: Cell<bool>,
    /// The edits the carets beyond the first have yet to follow.
    pub(crate) carets: crate::late::Late,
    /// Whether the view waits for its next layout pass to take its scroll view's new width (SN-S3).
    pub(crate) width: Cell<bool>,
    /// The lines edited lately, which wait before showing a diagnostic at their end (E130).
    #[cfg(feature = "lsp")]
    pub(crate) line_edits: RefCell<crate::held::diagnostics::Edits>,
}

impl ViewIvars {
    /// What a view over `document` holds before anything shows, whose copy against a crash is `recovery` and whose text
    /// system `content` is.
    fn new(
        cx: std::rc::Rc<super::State>,
        parts: &'static dyn Parts,
        document: Document,
        workspace: WorkspaceId,
        recovery: RecoveryId,
        content: Retained<NSTextContentStorage>,
    ) -> ViewIvars {
        let serial = ide_ui_common::text_view::new_serial();
        ViewIvars {
            cx,
            parts,
            sync: super::sync::Sync::of(&document),
            document: RefCell::new(document),
            _content: RefCell::new(Some(content)),
            applying: Cell::new(false),
            workspace,
            tab: Cell::new(None),
            font_size: Cell::new(13.0),
            indent: RefCell::new("    ".into()),
            spacing: RefCell::new(crate::held::indent::State::default()),
            paint: crate::held::paint::Paint::default(),
            around: super::around::Around::default(),
            file: super::file::File::new(recovery),
            #[cfg(feature = "lsp")]
            lsp: RefCell::new(ide_ui_lsp::ViewState::new(serial)),
            serial,
            marks: RefCell::new(crate::held::changes::Marks::default()),
            vim: RefCell::new(Default::default()),
            folds: RefCell::new(crate::held::folds::Folds::default()),
            #[cfg(feature = "syntax")]
            parse: RefCell::new(crate::held::structure::Parse::default()),
            carets: RefCell::new(crate::held::carets::Carets::default()),
            found: RefCell::new(None),
            #[cfg(feature = "lsp")]
            added: Added::default(),
            #[cfg(feature = "blame")]
            blame: RefCell::new(crate::held::blame::State::default()),
            #[cfg(feature = "prediction")]
            predict: RefCell::new(crate::prediction::ViewState::default()),
            watches: RefCell::new(Vec::new()),
            laid_out: Cell::new(None),
            viewport: crate::held::viewport::Cache::default(),
            due: Due::default(),
            excerpt: crate::held::excerpt::Held::default(),
        }
    }
}

/// Everything that makes a text view: its text container and what it holds, until the view takes both.
pub(crate) struct Making {
    container: Retained<NSTextContainer>,
    ivars: Box<ViewIvars>,
}

impl Making {
    /// Makes a TextKit 2 text system of its own for a text view over `document`, whose copy against a crash is
    /// `recovery` and whose parts `parts` are.
    pub(crate) fn new(
        cx: std::rc::Rc<super::State>,
        parts: &'static dyn Parts,
        document: Document,
        workspace: WorkspaceId,
        recovery: RecoveryId,
    ) -> Making {
        let content = NSTextContentStorage::new();
        let layout = crate::gaps::GapLayoutManager::new();
        content.addTextLayoutManager(&layout);
        let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(1.0e7, f64::MAX));
        container.setWidthTracksTextView(false);
        layout.setTextContainer(Some(&container));
        Making {
            container,
            ivars: Box::new(ViewIvars::new(cx, parts, document, workspace, recovery, content)),
        }
    }

    /// The text container and the ivars as the arguments of the view's initializer, which takes the ivars over.
    pub(crate) fn into_arguments(self) -> (Retained<NSTextContainer>, *mut c_void) {
        (self.container, Box::into_raw(self.ivars).cast())
    }
}

impl EditorTextView {
    /// The view over a text system of its own: `ivars` are those of [`Making::into_arguments`], which it takes over.
    pub(super) fn init(this: Allocated<Self>, container: &NSTextContainer, ivars: *mut c_void) -> Retained<Self> {
        // SAFETY: The pointer is a boxed `ViewIvars` that `Making::into_arguments` gave away, for this call alone.
        let ivars = unsafe { Box::from_raw(ivars.cast::<ViewIvars>()) };
        let this = this.set_ivars(*ivars);
        let frame = ide_ui_common::style::START_FRAME;
        // SAFETY: NSTextView's designated initializer with a container of its own text system.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame, textContainer: container] };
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
    }

    /// The editors' state it is one of.
    pub(crate) fn cx(&self) -> &std::rc::Rc<super::State> {
        &self.ivars().cx
    }

    /// The parts above it.
    pub(crate) fn parts(&self) -> &'static dyn Parts {
        self.ivars().parts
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
