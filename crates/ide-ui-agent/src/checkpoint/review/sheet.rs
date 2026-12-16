//! The sheet of a turn's review over the agent tab's window: the review view, and below it „Verwerfen rückgängig“
//! on the leading side, „Abgewählte verwerfen“ and „Fertig“, the default button, on the trailing side.

use std::cell::RefCell;
use std::rc::Weak;

use ide_ui_common::util::{guarded, label, ns, set_action};
use ide_ui_git::review::{ReviewDiff, ReviewFile, ReviewOwner};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSFont, NSStackView, NSStackViewGravity, NSUserInterfaceLayoutOrientation,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSEdgeInsets, NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use crate::tab::AgentTab;

pub(crate) struct TargetIvars {
    tab: RefCell<Weak<AgentTab>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Target` does not implement Drop.
    /// The target of the turn bar's and the review sheet's controls, which reaches its tab weakly.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentTurnReviewTarget"]
    #[ivars = TargetIvars]
    pub(crate) struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(ideTurnReviewOpen:))]
        fn open(&self, _sender: Option<&AnyObject>) {
            self.on_tab(super::open);
        }

        #[unsafe(method(ideTurnReviewReject:))]
        fn reject(&self, _sender: Option<&AnyObject>) {
            self.on_tab(super::reject);
        }

        #[unsafe(method(ideTurnReviewUndo:))]
        fn undo(&self, _sender: Option<&AnyObject>) {
            self.on_tab(super::undo);
        }

        #[unsafe(method(ideTurnReviewDone:))]
        fn done(&self, _sender: Option<&AnyObject>) {
            self.on_tab(super::done);
        }
    }
);

impl Target {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Target> {
        let this = Target::alloc(mtm).set_ivars(TargetIvars {
            tab: RefCell::new(Weak::new()),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    pub(super) fn attach(&self, tab: Weak<AgentTab>) {
        self.ivars().tab.replace(tab);
    }

    fn on_tab(&self, f: fn(&AgentTab)) {
        guarded((), || {
            let tab = self.ivars().tab.borrow().upgrade();
            if let Some(tab) = tab {
                f(&tab);
            }
        });
    }
}

/// The open sheet with the controls whose state follows the review.
pub(super) struct Sheet {
    window: Retained<NSWindow>,
    review: Retained<ReviewDiff>,
    reject: Retained<NSButton>,
    undo: Retained<NSButton>,
}

impl Sheet {
    pub(super) fn new(mtm: MainThreadMarker, target: &Target, owner: Box<dyn ReviewOwner>) -> Sheet {
        let heading = label(mtm, t("Änderungen des Zugs prüfen"));
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(NSFont::systemFontSize())));
        let hint = label(
            mtm,
            t("Abgewählte Abschnitte werden verworfen. Ein Doppelklick bearbeitet einen Abschnitt in seiner Datei."),
        );
        hint.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let review = ReviewDiff::new(mtm, owner);
        review.setTranslatesAutoresizingMaskIntoConstraints(false);
        review
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(640.0)
            .setActive(true);
        review
            .heightAnchor()
            .constraintGreaterThanOrEqualToConstant(380.0)
            .setActive(true);
        let undo = button(mtm, target, t("Verwerfen rückgängig"), sel!(ideTurnReviewUndo:));
        let reject = button(mtm, target, t("Abgewählte verwerfen"), sel!(ideTurnReviewReject:));
        let finish = button(mtm, target, t("Fertig"), sel!(ideTurnReviewDone:));
        finish.setKeyEquivalent(&ns("\r"));
        let bottom = NSStackView::new(mtm);
        bottom.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        bottom.setSpacing(ide_ui_common::style::space::S);
        bottom.addView_inGravity(&undo, NSStackViewGravity::Leading);
        bottom.addView_inGravity(&reject, NSStackViewGravity::Trailing);
        bottom.addView_inGravity(&finish, NSStackViewGravity::Trailing);
        let views: [&NSView; 4] = [&heading, &hint, &review, &bottom];
        let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
        stack.setSpacing(ide_ui_common::style::space::S);
        stack.setEdgeInsets(NSEdgeInsets {
            top: 20.0,
            left: 20.0,
            bottom: 20.0,
            right: 20.0,
        });
        stack.setCustomSpacing_afterView(ide_ui_common::style::space::M, &hint);
        stack.setCustomSpacing_afterView(ide_ui_common::style::space::M, &review);
        for part in [&*review as &NSView, &bottom] {
            part.widthAnchor()
                .constraintEqualToAnchor_constant(&stack.widthAnchor(), -40.0)
                .setActive(true);
        }
        let window = panel(mtm);
        window.setContentView(Some(&stack));
        Sheet {
            window,
            review,
            reject,
            undo,
        }
    }

    pub(super) fn begin(&self, parent: &NSWindow) {
        parent.beginSheet_completionHandler(&self.window, None);
    }

    /// Shows `files`, with „Abgewählte verwerfen“ on while `marked` and „Verwerfen rückgängig“ while `undoable`, both
    /// off while one of them runs.
    pub(super) fn show(&self, files: Vec<ReviewFile>, marked: bool, undoable: bool, busy: bool) {
        self.review.update(files);
        self.reject.setEnabled(marked && !busy);
        self.undo.setEnabled(undoable && !busy);
    }

    /// The excerpts open in the review.
    pub(super) fn excerpts(&self) -> Vec<Retained<NSView>> {
        self.review.excerpt_views()
    }

    #[cfg(feature = "selftest")]
    pub(super) fn window(&self) -> Retained<NSWindow> {
        self.window.clone()
    }

    /// Ends the sheet; its excerpts go, their unsaved changes kept in their files' tabs.
    pub(super) fn end(self) {
        self.review.release_excerpts();
        if let Some(parent) = self.window.sheetParent() {
            parent.endSheet(&self.window);
        }
        self.window.orderOut(None);
    }
}

fn button(mtm: MainThreadMarker, target: &Target, title: &str, action: Sel) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, target, action);
    button
}

fn panel(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(860.0, 620.0));
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let panel = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel
}
