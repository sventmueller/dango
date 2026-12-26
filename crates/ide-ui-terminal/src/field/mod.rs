//! The input field (E7, F209): a text view at the bottom of a session's pane where the command line is edited like
//! text on a Mac and sent as one piece; ↑ and ↓ step through the field's history, ⌃R searches it, ⌃C clears the
//! field and Escape leaves it for raw typing until the next prompt. It shows only while the shell waits for input.
//! As in Warp with Tab set to take suggestions, a suggestion shows faint after the text: → or ⌃F take it, Tab where
//! it is the one line meant rather than one candidate of several, ⌃→ its next word. ⌃Space, or Tab otherwise, opens
//! the completion menu, and the command's parts have colours of their own.

mod colour;
mod glue;
mod menu;
mod raw;
mod suggest;
mod tint;
mod vim_glue;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSResponder, NSTextInputClient, NSTextView, NSView};

use crate::held::field::{InputField, set_text, text_of};
use crate::held::menu::Caret;
use crate::view::ViewHandle;
use ide_ui_common::ui_size;
use ide_ui_common::util::guarded;

/// What the field's text view keeps: the way back to the session view it belongs to.
pub(crate) struct Ivars {
    view: ViewHandle,
}

define_class!(
    // SAFETY: NSTextView may be subclassed; `FieldText` adds plain ivars and does not implement Drop.
    #[unsafe(super(NSTextView, objc2_app_kit::NSText, NSView, NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermInputFieldText"]
    #[ivars = Ivars]
    pub(crate) struct FieldText;

    impl FieldText {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !guarded(false, || self.handle_key(event)) {
                // SAFETY: The overridden method with its own argument, as AppKit calls it.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: The overridden method, as AppKit calls it.
            let accepted: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if accepted {
                guarded((), || crate::host::events_host().changed(self.ivars().view.id(), crate::Change::Focused));
            }
            accepted
        }

        #[unsafe(method(copy:))]
        fn copy_action(&self, sender: Option<&AnyObject>) {
            if guarded(false, || self.copy_terminal_selection()) {
                return;
            }
            // SAFETY: The overridden method with its own argument, as AppKit calls it.
            let () = unsafe { msg_send![super(self), copy: sender] };
        }

        #[unsafe(method(didChangeText))]
        fn did_change_text(&self) {
            // SAFETY: The overridden method, as AppKit calls it.
            let () = unsafe { msg_send![super(self), didChangeText] };
            guarded((), || {
                if let Some(view) = self.ivars().view.get() {
                    view.ivars().field.text_changed(&view);
                }
            });
        }
    }
);

impl FieldText {
    /// ⌘C with nothing selected in the field copies what is selected in the terminal above it; whether it did.
    fn copy_terminal_selection(&self) -> bool {
        if self.selectedRange().length > 0 {
            return false;
        }
        let Some(view) = self
            .ivars()
            .view
            .get()
            .filter(|view| view.ivars().process.selected_text().is_some())
        else {
            return false;
        };
        view.ivars().process.copy_selection();
        true
    }

    /// Handles the keys the field gives a meaning of its own; whether it did.
    fn handle_key(&self, event: &NSEvent) -> bool {
        // Return, Esc, Tab and the arrows belong to the input method while it composes.
        if self.hasMarkedText() {
            return false;
        }
        let Some(view) = self.ivars().view.get() else {
            return false;
        };
        if let Some(handled) = vim_glue::vim_key(self, &view, event) {
            return handled;
        }
        let flags = event.modifierFlags();
        let control = flags.contains(NSEventModifierFlags::Control);
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let key = event
            .charactersIgnoringModifiers()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let at_end = self.selectedRange().location >= self.string().length();
        let caret = if at_end { Caret::AtEnd } else { Caret::Inside };
        let (field, menu) = (&view.ivars().field, &view.ivars().menu);
        if let Some(handled) = menu.key(&view, event.keyCode(), shift, caret) {
            return handled;
        }
        match (event.keyCode(), key.as_str()) {
            (36 | 76, _) if !shift => {
                field.submit(&view);
                true
            }
            (126, _) if self.on_first_line() => {
                field.history(true);
                true
            }
            (125, _) if self.on_last_line() => {
                field.history(false);
                true
            }
            (53, _) => {
                field.leave(&view);
                true
            }
            (124, _) if control => field.accept_word(&view),
            (124, _) if at_end => field.accept(&view),
            (_, "f") if control => field.accept(&view),
            (_, "e") if control && at_end => field.accept(&view),
            (48, _) if !shift && field.tab_accept(&view) => true,
            (48, _) => {
                menu.complete_field(&view);
                true
            }
            (49, _) if control => {
                menu.complete_field(&view);
                true
            }
            (_, "c") if control => {
                set_text(self, "");
                true
            }
            (_, "r") if control => {
                field.search();
                true
            }
            _ => false,
        }
    }

    fn on_first_line(&self) -> bool {
        let text = text_of(self);
        let caret = self.selectedRange().location.min(text.encode_utf16().count());
        let before: String = String::from_utf16_lossy(&text.encode_utf16().take(caret).collect::<Vec<_>>());
        !before.contains('\n')
    }

    fn on_last_line(&self) -> bool {
        let text = text_of(self);
        let caret = self.selectedRange().location.min(text.encode_utf16().count());
        let after: String = String::from_utf16_lossy(&text.encode_utf16().skip(caret).collect::<Vec<_>>());
        !after.contains('\n')
    }
}

/// A hidden field for the view `view`, with the first TextKit 2 stack of the app; a session builds it only once it is
/// to show.
fn input(mtm: MainThreadMarker, view: ViewHandle) -> InputField {
    let this = FieldText::alloc(mtm).set_ivars(Ivars { view: view.clone() });
    // SAFETY: TextKit 2's initializer of a text view, called once on the newly allocated object.
    let text: Retained<FieldText> = unsafe { msg_send![super(this), initUsingTextLayoutManager: true] };
    let input = InputField::new(mtm, text.into_super());
    ui_size::keep(&*input.root, ui_size::Aspect::Layout, move |_| {
        if let Some(view) = view.get()
            && let Some(input) = view.ivars().field.input()
        {
            input.fit();
        }
    });
    input
}
