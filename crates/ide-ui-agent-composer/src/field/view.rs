//! The Objective-C side of a compose field: its text view, and the target of its chips and completions, which is the
//! text view's delegate too, and its text storage's. Each call finds the field through a weak reference and hands over.

use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSDragOperation, NSDraggingInfo, NSEvent, NSEventModifierFlags, NSPasteboard, NSPasteboardType,
    NSPasteboardTypePNG, NSPasteboardTypeString, NSPasteboardTypeTIFF, NSTextDelegate, NSTextInputClient,
    NSTextStorage, NSTextStorageDelegate, NSTextStorageEditActions, NSTextView, NSTextViewDelegate,
};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol, NSRange, NSRect, NSSize};

use super::ComposeField;
use crate::style;
use crate::ui::tag;
use ide_ui_common::constant;
use ide_ui_common::paint;
use ide_ui_common::util::guarded;

const TAB_KEY: u16 = 48;

pub struct Ivars {
    field: Weak<ComposeField>,
}

define_class!(
    // SAFETY: NSTextView has no subclassing requirements and `FieldText` does not implement Drop.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentComposerText"]
    #[ivars = Ivars]
    pub struct FieldText;

    unsafe impl NSObjectProtocol for FieldText {}

    impl FieldText {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let handled = guarded(false, || self.key(event));
            if !handled {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let accepted: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            guarded((), || {
                if accepted && let Some(field) = self.field() {
                    field.focused(true);
                }
            });
            accepted
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            guarded((), || {
                if resigned && let Some(field) = self.field() {
                    field.focused(false);
                }
            });
            resigned
        }

        /// A view that leaves its place, as when its pane is split, loses the focus without resigning it.
        #[unsafe(method(viewDidMoveToWindow))]
        fn view_did_move_to_window(&self) {
            // SAFETY: The overridden method, which takes nothing.
            let () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            guarded((), || {
                if let Some(field) = self.field()
                    && !field.has_focus()
                {
                    field.focused(false);
                }
            });
        }

        #[unsafe(method(paste:))]
        fn paste(&self, sender: Option<&AnyObject>) {
            let pasteboard = NSPasteboard::generalPasteboard();
            let taken = guarded(false, || self.field().is_some_and(|field| field.take_pasteboard(&pasteboard)));
            if !taken {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), paste: sender] };
            }
        }

        /// Images are readable too, or AppKit would disable Paste while the pasteboard holds only a picture.
        #[unsafe(method_id(readablePasteboardTypes))]
        fn readable_types(&self) -> Retained<NSArray<NSPasteboardType>> {
            NSArray::from_slice(&[
                constant!(NSPasteboardTypeString),
                constant!(NSPasteboardTypePNG),
                constant!(NSPasteboardTypeTIFF),
            ])
        }

        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, _sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            NSDragOperation::Copy
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let pasteboard = sender.draggingPasteboard();
            let taken = guarded(false, || self.field().is_some_and(|field| field.take_pasteboard(&pasteboard)));
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            taken || unsafe { msg_send![super(self), performDragOperation: sender] }
        }
    }
);

impl FieldText {
    fn field(&self) -> Option<Rc<ComposeField>> {
        self.ivars().field.upgrade()
    }

    /// Whether the field takes the key of `event` itself: ⌃Tab leaves, Return takes a completion or submits.
    fn key(&self, event: &NSEvent) -> bool {
        let code = event.keyCode();
        let flags = event.modifierFlags();
        // Tab is text here; ⌃Tab and ⌃⇧Tab leave, as in any macOS text view, which binds only ⌃Tab.
        if code == TAB_KEY && flags.contains(NSEventModifierFlags::Control) {
            if let Some(window) = self.window() {
                if flags.contains(NSEventModifierFlags::Shift) {
                    window.selectPreviousKeyView(Some(self));
                } else {
                    window.selectNextKeyView(Some(self));
                }
            }
            return true;
        }
        let newline = flags.contains(NSEventModifierFlags::Shift) || flags.contains(NSEventModifierFlags::Option);
        if !(code == 36 || code == 76) || newline || self.hasMarkedText() {
            return false;
        }
        let Some(field) = self.field() else {
            return true;
        };
        if field.complete() {
            return true;
        }
        if !field.setup.return_sends && !flags.contains(NSEventModifierFlags::Command) {
            return false;
        }
        if let Some(hooks) = field.hooks() {
            hooks.submit();
        }
        true
    }
}

/// The growing text view the user types into, which tells `field` what happens.
pub(super) fn text_view(
    mtm: MainThreadMarker,
    field: Weak<ComposeField>,
    target: &FieldTarget,
    frame: NSRect,
) -> Retained<FieldText> {
    let this = FieldText::alloc(mtm).set_ivars(Ivars { field });
    // SAFETY: NSTextView's initializer, called once on the newly allocated object.
    let text: Retained<FieldText> = unsafe { msg_send![super(this), initWithFrame: frame] };
    text.setRichText(false);
    text.setFont(Some(&style::chat_body()));
    text.setTextColor(Some(&paint::text()));
    text.setDrawsBackground(false);
    text.setAllowsUndo(true);
    text.setAutomaticQuoteSubstitutionEnabled(false);
    text.setAutomaticDashSubstitutionEnabled(false);
    text.setTextContainerInset(NSSize::new(0.0, 2.0));
    // SAFETY: A text view keeps its text container alive as long as it lives.
    if let Some(container) = unsafe { text.textContainer() } {
        container.setLineFragmentPadding(0.0);
    }
    text.setDelegate(Some(ProtocolObject::from_ref(target)));
    text.registerForDraggedTypes(&NSArray::from_slice(&[
        // SAFETY: AppKit sets its pasteboard type constants when it loads.
        unsafe { objc2_app_kit::NSPasteboardTypeFileURL },
        constant!(NSPasteboardTypePNG),
        constant!(NSPasteboardTypeTIFF),
        constant!(NSPasteboardTypeString),
    ]));
    text
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `FieldTarget` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEComposeFieldTarget"]
    #[ivars = Ivars]
    pub struct FieldTarget;

    unsafe impl NSObjectProtocol for FieldTarget {}

    unsafe impl NSTextDelegate for FieldTarget {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            self.on_field(|field| field.text_did_change());
        }
    }

    unsafe impl NSTextStorageDelegate for FieldTarget {
        #[unsafe(method(textStorage:didProcessEditing:range:changeInLength:))]
        fn storage_edited(&self, _storage: &NSTextStorage, mask: NSTextStorageEditActions, range: NSRange, delta: isize) {
            guarded((), || {
                if mask.contains(NSTextStorageEditActions::EditedCharacters) {
                    self.on_field(|field| field.storage_edited(range, delta));
                }
            });
        }
    }

    unsafe impl NSTextViewDelegate for FieldTarget {
        #[unsafe(method(textView:doCommandBySelector:))]
        fn do_command(&self, _view: &NSTextView, command: Sel) -> bool {
            guarded(false, || self.ivars().field.upgrade().is_some_and(|field| field.command(command)))
        }
    }

    impl FieldTarget {
        #[unsafe(method(ideFieldRemove:))]
        fn remove(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, ComposeField::remove);
        }

        #[unsafe(method(ideFieldUseOffer:))]
        fn use_offer(&self, _sender: Option<&AnyObject>) {
            self.on_field(|field| {
                if let Some(hooks) = field.hooks() {
                    hooks.use_offer();
                }
            });
        }

        #[unsafe(method(ideFieldSuggest:))]
        fn suggest(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, ComposeField::pick);
        }
    }
);

impl FieldTarget {
    pub(super) fn new(mtm: MainThreadMarker, field: Weak<ComposeField>) -> Retained<FieldTarget> {
        let this = Self::alloc(mtm).set_ivars(Ivars { field });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    pub(super) fn weak(&self) -> Weak<ComposeField> {
        self.ivars().field.clone()
    }

    fn on_field(&self, f: impl FnOnce(&ComposeField)) {
        guarded((), || {
            if let Some(field) = self.ivars().field.upgrade() {
                f(&field);
            }
        });
    }

    fn on_index(&self, sender: Option<&AnyObject>, f: impl FnOnce(&ComposeField, usize)) {
        guarded((), || {
            if let (Some(field), Ok(index)) = (self.ivars().field.upgrade(), usize::try_from(tag(sender))) {
                f(&field, index);
            }
        });
    }
}
