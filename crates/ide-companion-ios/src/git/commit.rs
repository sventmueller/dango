//! The sheet that commits every change of a workspace with a message the user writes.

use std::cell::{Cell, OnceCell};

use ide_companion::Action;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSObjectProtocol};
use objc2_ui_kit::{
    UIBarButtonItem, UIColor, UIContentSizeCategoryAdjusting, UIEdgeInsets, UILabel, UINavigationController,
    UIResponder, UIScrollViewDelegate, UISheetPresentationControllerDetent, UITextView, UITextViewDelegate, UIView,
    UIViewController,
};
use splat_i18n::t;

use crate::appearance::{guarded, ns};
use crate::list::ListController;
use crate::screen;
use crate::view_kit::{Text, activate, label, round};

/// What a commit needs besides its message.
pub(super) struct Draft {
    pub(super) workspace: String,
    /// The HEAD the user saw, which the Mac checks (E249).
    pub(super) head: String,
    /// What is committed, such as „3 Änderungen auf main“.
    pub(super) summary: String,
    pub(super) demo: bool,
}

const INSET: f64 = 12.0;

pub(crate) struct Ivars {
    draft: Draft,
    done: Box<dyn Fn()>,
    text: OnceCell<Retained<UITextView>>,
    placeholder: OnceCell<Retained<UILabel>>,
    item: OnceCell<Retained<UIBarButtonItem>>,
    sending: Cell<bool>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `CommitController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionCommit"]
    #[ivars = Ivars]
    pub(crate) struct CommitController;

    unsafe impl NSObjectProtocol for CommitController {}

    impl CommitController {
        #[unsafe(method(viewDidAppear:))]
        fn did_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            guarded((), || {
                if let Some(text) = self.ivars().text.get() {
                    text.becomeFirstResponder();
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for CommitController {}

    unsafe impl UITextViewDelegate for CommitController {
        #[unsafe(method(textViewDidChange:))]
        fn changed(&self, _text: &UITextView) {
            guarded((), || self.update());
        }
    }
);

/// Shows the commit sheet over `from`; `done` runs once the Mac committed.
pub(super) fn present(from: &ListController, draft: Draft, done: impl Fn() + 'static) {
    let mtm = from.mtm();
    let this = CommitController::alloc(mtm).set_ivars(Ivars {
        draft,
        done: Box::new(done),
        text: OnceCell::new(),
        placeholder: OnceCell::new(),
        item: OnceCell::new(),
        sending: Cell::new(false),
    });
    // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
    let this: Retained<CommitController> = unsafe { msg_send![super(this), init] };
    this.setTitle(Some(&ns(t("Commit"))));
    screen::subtitle(&this.navigationItem(), Some(&this.ivars().draft.summary));
    this.build(mtm);
    let navigation = UINavigationController::initWithRootViewController(UINavigationController::alloc(mtm), &this);
    if let Some(sheet) = navigation.sheetPresentationController() {
        sheet.setDetents(&NSArray::from_retained_slice(&[
            UISheetPresentationControllerDetent::mediumDetent(mtm),
            UISheetPresentationControllerDetent::largeDetent(mtm),
        ]));
        sheet.setPrefersGrabberVisible(true);
    }
    from.presentViewController_animated_completion(&navigation, true, None);
}

impl CommitController {
    fn build(&self, mtm: MainThreadMarker) {
        let weak = Weak::from(self);
        let cancel = screen::bar_item(mtm, t("Abbrechen"), None, false, move || {
            if let Some(this) = weak.load() {
                this.dismissViewControllerAnimated_completion(true, None);
            }
        });
        self.navigationItem().setLeftBarButtonItem(Some(&cancel));
        let weak = Weak::from(self);
        let commit = screen::bar_item(mtm, t("Commit"), None, true, move || {
            if let Some(this) = weak.load() {
                this.commit();
            }
        });
        commit.setEnabled(false);
        self.navigationItem().setRightBarButtonItem(Some(&commit));
        let _ = self.ivars().item.set(commit);
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemGroupedBackgroundColor()));
        let (field, text, placeholder) = self.field(mtm);
        let note = label(
            mtm,
            t("Committet alle Änderungen des Arbeitsbereichs."),
            &Text::Footnote.font(),
            &UIColor::secondaryLabelColor(),
            0,
        );
        for part in [&*field, &*note.clone().into_super()] {
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
            view.addSubview(part);
        }
        let safe = view.safeAreaLayoutGuide();
        activate(&[
            field
                .topAnchor()
                .constraintEqualToAnchor_constant(&safe.topAnchor(), 8.0),
            field
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&safe.leadingAnchor(), 16.0),
            field
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&safe.trailingAnchor(), -16.0),
            note.topAnchor()
                .constraintEqualToAnchor_constant(&field.bottomAnchor(), 8.0),
            note.leadingAnchor()
                .constraintEqualToAnchor_constant(&field.leadingAnchor(), 16.0),
            note.trailingAnchor()
                .constraintEqualToAnchor_constant(&field.trailingAnchor(), -16.0),
            note.bottomAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&view.keyboardLayoutGuide().topAnchor(), -8.0),
            field.heightAnchor().constraintGreaterThanOrEqualToConstant(120.0),
        ]);
        let _ = self.ivars().text.set(text);
        let _ = self.ivars().placeholder.set(placeholder);
    }

    /// The rounded box with the message's text view and its placeholder.
    fn field(&self, mtm: MainThreadMarker) -> (Retained<UIView>, Retained<UITextView>, Retained<UILabel>) {
        let field = UIView::new(mtm);
        field.setBackgroundColor(Some(&UIColor::secondarySystemGroupedBackgroundColor()));
        round(&field, 10.0);
        let text = UITextView::new(mtm);
        // SAFETY: the font is a valid object the view retains; the controller owns the view and outlives it.
        unsafe {
            text.setFont(Some(&Text::Body.font()));
            text.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        text.setAdjustsFontForContentSizeCategory(true);
        text.setBackgroundColor(Some(&UIColor::clearColor()));
        text.setTextContainerInset(UIEdgeInsets {
            top: INSET,
            left: INSET,
            bottom: INSET,
            right: INSET,
        });
        text.textContainer().setLineFragmentPadding(0.0);
        let placeholder = label(
            mtm,
            t("Commit-Nachricht"),
            &Text::Body.font(),
            &UIColor::placeholderTextColor(),
            1,
        );
        for part in [
            &*text.clone().into_super().into_super(),
            &*placeholder.clone().into_super(),
        ] {
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
            field.addSubview(part);
        }
        activate(&[
            text.topAnchor().constraintEqualToAnchor(&field.topAnchor()),
            text.bottomAnchor().constraintEqualToAnchor(&field.bottomAnchor()),
            text.leadingAnchor().constraintEqualToAnchor(&field.leadingAnchor()),
            text.trailingAnchor().constraintEqualToAnchor(&field.trailingAnchor()),
            placeholder
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&field.leadingAnchor(), INSET),
            placeholder
                .topAnchor()
                .constraintEqualToAnchor_constant(&field.topAnchor(), INSET),
        ]);
        (field, text, placeholder)
    }

    fn message(&self) -> String {
        self.ivars()
            .text
            .get()
            .map(|text| text.text().to_string().trim().to_owned())
            .unwrap_or_default()
    }

    fn update(&self) {
        let ivars = self.ivars();
        let message = self.message();
        if let Some(placeholder) = ivars.placeholder.get() {
            let typed = ivars.text.get().is_some_and(|text| text.text().length() > 0);
            placeholder.setHidden(typed);
        }
        if let Some(item) = ivars.item.get() {
            item.setEnabled(!message.is_empty() && !ivars.sending.get());
        }
        if let Some(text) = ivars.text.get() {
            text.setEditable(!ivars.sending.get());
        }
    }

    fn commit(&self) {
        let message = self.message();
        if message.is_empty() || self.ivars().sending.get() {
            return;
        }
        let draft = &self.ivars().draft;
        let action = Action::Commit {
            workspace: draft.workspace.clone(),
            message,
            head: draft.head.clone(),
        };
        self.ivars().sending.set(true);
        self.update();
        screen::perform(self, action, draft.demo, |this: &Self, ok| {
            this.ivars().sending.set(false);
            if ok {
                (this.ivars().done)();
                this.dismissViewControllerAnimated_completion(true, None);
            } else {
                this.update();
            }
        });
    }
}
