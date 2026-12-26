//! The editor as AppKit has it: what AppKit asks of the text view goes to the parts that answer it, and what the view
//! asks of the parts comes here as [`Parts`].

use ide_document::Document;
use ide_document::recovery::RecoveryId;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSSelectionAffinity};
use objc2_foundation::{NSArray, NSObjectProtocol, NSRange, NSValue};

use crate::actions::EditorActions;
use crate::view::{EditorTextView, Making, State};

define_class!(
    // SAFETY: The text view may be subclassed and `WiredEditor` does not implement Drop.
    /// The editor's text view with the parts in AppKit's way.
    #[unsafe(super(EditorActions))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorTextView"]
    struct WiredEditor;

    unsafe impl NSObjectProtocol for WiredEditor {}

    impl WiredEditor {
        #[unsafe(method(insertNewline:))]
        fn insert_newline(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::editing::newline(self));
        }

        #[unsafe(method(insertTab:))]
        fn insert_tab(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::editing::tab(self));
        }

        #[unsafe(method(insertBacktab:))]
        fn insert_backtab(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::editing::untab(self));
        }

        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, text: &AnyObject, range: NSRange) {
            let _interval = self.guarded(None, || Some(ide_core::signpost::begin(ide_core::signpost::name!("keystroke"))));
            if self.guarded(false, || crate::editing::double_space(self, text, range)) {
                return;
            }
            if self.guarded(false, || crate::vim::insert_text(self, text)) {
                return;
            }
            #[cfg(feature = "prediction")]
            self.guarded((), || crate::predict::before_edit(self));
            if self.guarded(false, || crate::multi::insert(self, text, range)) {
                return;
            }
            let handled = self.guarded(false, || crate::editing::typed(self, text, range));
            if !handled {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), insertText: text, replacementRange: range] };
            }
            #[cfg(feature = "lsp")]
            self.guarded((), || {
                if !crate::multi::replaying(self) {
                    crate::lsp::typed(self.editor(), text);
                }
            });
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, text: &AnyObject, selected: NSRange, replacement: NSRange) {
            let composing = self.guarded(false, || crate::multi::begin_composing(self));
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe {
                msg_send![super(self), setMarkedText: text, selectedRange: selected, replacementRange: replacement]
            };
            if composing {
                self.guarded((), || crate::multi::end_composing(self));
            }
        }

        #[unsafe(method(shouldChangeTextInRange:replacementString:))]
        fn should_change_text(&self, range: NSRange, text: Option<&objc2_foundation::NSString>) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            self.guarded(true, || crate::bounds::allows(self, range))
                && unsafe { msg_send![super(self), shouldChangeTextInRange: range, replacementString: text] }
        }

        #[unsafe(method(shouldChangeTextInRanges:replacementStrings:))]
        fn should_change_texts(&self, ranges: &NSArray<NSValue>, texts: Option<&NSArray<objc2_foundation::NSString>>) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            self.guarded(true, || {
                ranges
                    .iter()
                    .all(|range| range.get_range().is_none_or(|range| crate::bounds::allows(self, range)))
            })
                && unsafe { msg_send![super(self), shouldChangeTextInRanges: ranges, replacementStrings: texts] }
        }

        #[unsafe(method(setSelectedRanges:affinity:stillSelecting:))]
        fn set_selected_ranges(&self, ranges: &NSArray<NSValue>, affinity: NSSelectionAffinity, still: bool) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setSelectedRanges: ranges, affinity: affinity, stillSelecting: still] };
            if !still {
                self.guarded((), || crate::selection::moved(self));
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.guarded(false, || {
                crate::vim::control_key(self, event) || crate::editing::menu_shortcut(self, event)
            }) {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            if self.guarded(false, || crate::vim::control_key(self, event)) {
                true
            } else {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                unsafe { msg_send![super(self), performKeyEquivalent: event] }
            }
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.guarded((), || {
                crate::vim::focus_lost(self);
                crate::multi::end_typing(self);
                crate::auto_save::left(self);
            });
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            unsafe { msg_send![super(self), resignFirstResponder] }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let took: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if took {
                self.guarded((), || {
                    crate::host::tools().moved(self, true);
                    crate::auto_save::came_back(self);
                });
            }
            took
        }

        #[unsafe(method(paste:))]
        fn paste(&self, sender: Option<&AnyObject>) {
            if !self.guarded(false, || crate::multi::paste(self) || crate::markdown::paste(self)) {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), paste: sender] };
            }
        }

        #[unsafe(method(copy:))]
        fn copy(&self, sender: Option<&AnyObject>) {
            if !self.guarded(false, || crate::multi::copy(self)) {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), copy: sender] };
            }
        }

        #[unsafe(method(cut:))]
        fn cut(&self, sender: Option<&AnyObject>) {
            if !self.guarded(false, || crate::multi::cut(self)) {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), cut: sender] };
            }
        }

        #[unsafe(method(doCommandBySelector:))]
        fn do_command(&self, command: Sel) {
            #[cfg(feature = "dictation")]
            if (command == objc2::sel!(cancelOperation:) || command == objc2::sel!(complete:))
                && self.guarded(false, || ide_ui_dictation::cancel_in(&self.cx().neighbours.dictation, self))
            {
                return;
            }
            if self.guarded(false, || {
                self.parts().extras().iter().any(|extra| extra.command(self, command))
                    || crate::editing::shifts_lines(self, command)
                    || crate::multi::command(self, command)
                    || crate::vim::command(self, command)
            }) {
                return;
            }
            #[cfg(feature = "prediction")]
            self.guarded((), || crate::predict::before_command(self, command));
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), doCommandBySelector: command] };
            #[cfg(feature = "lsp")]
            self.guarded((), || crate::lsp::after_command(self.editor(), command));
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(complete:))]
        fn complete(&self, sender: Option<&AnyObject>) {
            if !self.guarded(false, || crate::lsp::complete(self.editor())) {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), complete: sender] };
            }
        }

        #[unsafe(method(textViewportLayoutControllerDidLayout:))]
        fn viewport_did_layout(&self, controller: &AnyObject) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), textViewportLayoutControllerDidLayout: controller] };
            self.guarded((), || {
                let moved = crate::viewport::laid_out(self);
                if moved {
                    crate::whitespace::redraw(self);
                }
                crate::overlay::laid_out(self);
                crate::highlight::laid_out(self);
                for extra in self.parts().extras() {
                    extra.laid_out(self, moved);
                }
            });
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            self.guarded((), || crate::wrapping::fit_width_due(self));
            // SAFETY: The overridden method without arguments, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), layout] };
        }

        #[unsafe(method(viewDidEndLiveResize))]
        fn did_end_live_resize(&self) {
            // SAFETY: The overridden method without arguments, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), viewDidEndLiveResize] };
            self.guarded((), || crate::wrapping::resize_ended(self));
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), mouseMoved: event] };
            self.guarded((), || {
                crate::lsp::mouse_moved(self.editor(), event);
                #[cfg(feature = "blame")]
                crate::blame::mouse_moved(self, event);
                // The text view has just set its I-beam; over a hint that leads somewhere the hand wins.
                let point = self.convertPoint_fromView(event.locationInWindow(), None);
                if crate::insets::hits(self, point) {
                    objc2_app_kit::NSCursor::pointingHandCursor().set();
                }
            });
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, event: &NSEvent) -> Option<Retained<objc2_app_kit::NSMenu>> {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let menu: Option<Retained<objc2_app_kit::NSMenu>> = unsafe { msg_send![super(self), menuForEvent: event] };
            if let Some(menu) = &menu {
                self.guarded((), || crate::context_menu::extend(self, menu));
            }
            menu
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let handled = self.guarded(false, || {
                let point = self.convertPoint_fromView(event.locationInWindow(), None);
                crate::fold::click(self, point) || crate::multi::option_mouse(self, event)
            });
            #[cfg(feature = "lsp")]
            let handled = handled
                || self.guarded(false, || {
                    crate::insets::click_gap(self, event) || crate::lsp::command_click(self.editor(), event)
                });
            if handled {
                return;
            }
            #[cfg(feature = "lsp")]
            let moved = self.guarded(None, || crate::insets::retarget(self, event));
            #[cfg(feature = "lsp")]
            let event = moved.as_deref().unwrap_or(event);
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), mouseDown: event] };
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(setTypingAttributes:))]
        fn set_typing_attributes(&self, attributes: &objc2_foundation::NSDictionary<objc2_foundation::NSString, AnyObject>) {
            let clean = self.guarded(None, || crate::insets::without_kern(attributes));
            let attributes = clean.as_deref().unwrap_or(attributes);
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setTypingAttributes: attributes] };
        }

        #[unsafe(method(undo:))]
        fn undo(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                crate::multi::end_typing(self);
                crate::vim::before_undo(self);
                self.window_undo(objc2::sel!(undo:), sender);
            });
        }

        #[unsafe(method(redo:))]
        fn redo(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                crate::multi::end_typing(self);
                crate::vim::before_undo(self);
                self.window_undo(objc2::sel!(redo:), sender);
            });
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &objc2_app_kit::NSMenuItem) -> bool {
            let answer = self.guarded(None, || {
                let cx = self.cx();
                self.validate_undo(item)
                    .or_else(|| crate::whitespace::validate(cx, item))
                    .or_else(|| crate::vim::validate(cx, item))
                    .or_else(|| crate::saving::validate(item))
                    .or_else(|| crate::lines::validate(self, item))
                    .or_else(|| crate::local_history::validate(self, item))
                    .or_else(|| crate::host::tools().validate(self, item))
                    .or_else(|| crate::markdown::validate(self, item))
                    .or_else(|| self.parts().extras().iter().find_map(|extra| extra.validate(self, item)))
            });
            if let Some(enabled) = answer {
                enabled
            } else {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                unsafe { msg_send![super(self), validateMenuItem: item] }
            }
        }

        #[unsafe(method(scrollRangeToVisible:))]
        fn scroll_range_to_visible(&self, range: NSRange) {
            // AppKit's own lays out and keeps every paragraph up to the range, which in a large file is far more than
            // the text itself.
            let large = self.guarded(false, || self.document().is_large());
            if !large {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let () = unsafe { msg_send![super(self), scrollRangeToVisible: range] };
            }
            self.guarded((), || {
                if large {
                    crate::place::reveal_far(self, range.location);
                }
                #[cfg(feature = "sticky")]
                crate::sticky::keep_clear(self, range);
            });
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method_id(rectsForCharacterRange:))]
        fn found_rects(&self, range: NSRange) -> Option<Retained<NSArray<NSValue>>> {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let rects: Option<Retained<NSArray<NSValue>>> = unsafe { msg_send![super(self), rectsForCharacterRange: range] };
            self.guarded(rects.clone(), || crate::insets::beside_gaps(self, range, rects?))
        }
    }
);

/// A text view over `document` with a TextKit 2 text system of its own, whose copy against a crash is `recovery`.
pub(crate) fn create(
    mtm: MainThreadMarker,
    cx: State,
    document: Document,
    workspace: WorkspaceId,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    let (container, ivars) = Making::new(cx, crate::wiring::PARTS, document, workspace, recovery).into_arguments();
    let this = WiredEditor::alloc(mtm).set_ivars(());
    // SAFETY: The text view's initializer, called once, with the container and the ivars that belong together.
    let this: Retained<WiredEditor> =
        unsafe { msg_send![super(this), initIdeWithContainer: &*container, ivars: ivars] };
    this.into_super().into_super()
}
