//! A sheet to write a longer text in, such as a new order or a comment on one: a multi-line field, Cancel on the left
//! and the prominent button that sends it on the right.

use std::cell::{OnceCell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, UIBarButtonItem, UIBarButtonItemStyle, UIBarButtonSystemItem, UIColor,
    UIContentSizeCategoryAdjusting, UILayoutConstraintAxis, UINavigationController,
    UINavigationItemLargeTitleDisplayMode, UIResponder, UIScrollViewDelegate, UISheetPresentationControllerDetent,
    UIStackViewAlignment, UITextView, UITextViewDelegate, UIViewController,
};

use crate::kit::{Text, activate, label, round, stack};
use crate::look::{guarded, ns};
use crate::tap::action;

type Done = Box<dyn FnOnce(String)>;

pub(crate) struct Ivars {
    hint: String,
    text: OnceCell<Retained<UITextView>>,
    confirm: OnceCell<Retained<UIBarButtonItem>>,
    done: RefCell<Option<Done>>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `WritingController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionWriting"]
    #[ivars = Ivars]
    pub(crate) struct WritingController;

    unsafe impl NSObjectProtocol for WritingController {}

    impl WritingController {
        #[unsafe(method(viewWillAppear:))]
        fn will_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            guarded((), || {
                if let Some(text) = self.ivars().text.get() {
                    text.becomeFirstResponder();
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for WritingController {}

    unsafe impl UITextViewDelegate for WritingController {
        #[unsafe(method(textViewDidChange:))]
        fn changed(&self, _text: &UITextView) {
            guarded((), || self.update());
        }
    }
);

/// Shows the sheet titled `title` over `from`, `hint` above the field; `confirm` names the button that hands the
/// trimmed text to `done`, which is enabled once there is text.
pub(crate) fn present(
    from: &UIViewController,
    title: &str,
    hint: &str,
    confirm: &str,
    done: impl FnOnce(String) + 'static,
) {
    let mtm = from.mtm();
    let this = WritingController::alloc(mtm).set_ivars(Ivars {
        hint: hint.to_owned(),
        text: OnceCell::new(),
        confirm: OnceCell::new(),
        done: RefCell::new(Some(Box::new(done))),
    });
    // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
    let this: Retained<WritingController> = unsafe { msg_send![super(this), init] };
    this.setTitle(Some(&ns(title)));
    this.build(mtm, confirm);
    let navigation = UINavigationController::initWithRootViewController(UINavigationController::alloc(mtm), &this);
    if let Some(sheet) = navigation.sheetPresentationController() {
        let detents = [
            UISheetPresentationControllerDetent::mediumDetent(mtm),
            UISheetPresentationControllerDetent::largeDetent(mtm),
        ];
        sheet.setDetents(&objc2_foundation::NSArray::from_retained_slice(&detents));
        sheet.setPrefersGrabberVisible(true);
    }
    from.presentViewController_animated_completion(&navigation, true, None);
}

impl WritingController {
    fn build(&self, mtm: MainThreadMarker, confirm: &str) {
        let item = self.navigationItem();
        item.setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
        let cancel = UIBarButtonItem::initWithBarButtonSystemItem_primaryAction(
            UIBarButtonItem::alloc(mtm),
            UIBarButtonSystemItem::Cancel,
            Some(&action(self, |this: &Self| this.close(false))),
        );
        item.setLeftBarButtonItem(Some(&cancel));
        let send = UIBarButtonItem::initWithPrimaryAction(
            UIBarButtonItem::alloc(mtm),
            Some(&action(self, |this: &Self| this.close(true))),
        );
        send.setTitle(Some(&ns(confirm)));
        send.setStyle(UIBarButtonItemStyle::Prominent);
        send.setEnabled(false);
        item.setRightBarButtonItem(Some(&send));
        let _ = self.ivars().confirm.set(send);
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemGroupedBackgroundColor()));
        let text = UITextView::new(mtm);
        text.setFont(Some(&Text::Body.font()));
        text.setAdjustsFontForContentSizeCategory(true);
        text.setBackgroundColor(Some(&UIColor::secondarySystemGroupedBackgroundColor()));
        text.setTextContainerInset(objc2_ui_kit::UIEdgeInsets {
            top: 10.0,
            left: 8.0,
            bottom: 10.0,
            right: 8.0,
        });
        round(&text, 10.0);
        // SAFETY: the controller owns the view, so it outlives the view's weak reference to its delegate.
        unsafe { text.setDelegate(Some(ProtocolObject::from_ref(self))) };
        let hint = label(
            mtm,
            &self.ivars().hint,
            &Text::Footnote.font(),
            &UIColor::secondaryLabelColor(),
            0,
        );
        let column = stack(
            mtm,
            &[&hint, &text],
            UILayoutConstraintAxis::Vertical,
            8.0,
            UIStackViewAlignment::Fill,
        );
        column.setLayoutMarginsRelativeArrangement(true);
        column.setDirectionalLayoutMargins(NSDirectionalEdgeInsets {
            top: 12.0,
            leading: 20.0,
            bottom: 12.0,
            trailing: 20.0,
        });
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.addSubview(&column);
        let guide = view.safeAreaLayoutGuide();
        activate(&[
            column.topAnchor().constraintEqualToAnchor(&guide.topAnchor()),
            column.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            column.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
            column
                .bottomAnchor()
                .constraintEqualToAnchor(&view.keyboardLayoutGuide().topAnchor()),
        ]);
        let _ = self.ivars().text.set(text);
    }

    fn typed(&self) -> String {
        self.ivars()
            .text
            .get()
            .map(|t| t.text().to_string().trim().to_owned())
            .unwrap_or_default()
    }

    fn update(&self) {
        if let Some(confirm) = self.ivars().confirm.get() {
            confirm.setEnabled(!self.typed().is_empty());
        }
    }

    fn close(&self, send: bool) {
        let text = self.typed();
        let done = if send && !text.is_empty() {
            self.ivars().done.borrow_mut().take()
        } else {
            None
        };
        self.dismissViewControllerAnimated_completion(true, None);
        if let Some(done) = done {
            done(text);
        }
    }
}
