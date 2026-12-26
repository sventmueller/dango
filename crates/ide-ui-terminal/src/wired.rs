//! The terminal view as AppKit has it: what AppKit asks of the view goes to the parts that answer it.

use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_common::registry::Handle;
use ide_ui_common::workspace_host::WindowId;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSBitmapImageRep, NSDragOperation, NSDraggingInfo, NSEvent, NSMenu, NSMenuItem, NSMenuItemValidation, NSPasteboard,
    NSPasteboardTypeFileURL, NSPasteboardTypeString, NSResponder, NSTextInputClient, NSTrackingArea,
    NSTrackingAreaOptions, NSUserInterfaceLayoutDirection, NSView, NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSObject, NSObjectProtocol, NSPoint, NSRange, NSRangePointer, NSRect, NSSize,
    NSString, NSUInteger,
};

use crate::context_menu;
use crate::held::input::{KeyState, NOT_FOUND};
use crate::held::voice::Voice;
use crate::state::State;
use crate::view::{Ivars, TerminalView, Views};
use ide_ui_common::util::{guarded, ns};
use ide_ui_terminal_render::constant;

/// The place of a view among the open ones, which it leaves as it goes.
struct Registered {
    views: Rc<Views>,
    id: u64,
}

impl Drop for Registered {
    fn drop(&mut self) {
        self.views.open.remove(self.id);
        self.views.hidden.borrow_mut().forget(self.id);
    }
}

define_class!(
    // SAFETY: `TerminalView` may be subclassed and `WiredView` does not implement Drop; its ivars do, and objc2 drops
    // them when the view is deallocated.
    /// The terminal view with its parts in AppKit's way.
    #[unsafe(super(TerminalView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermSessionView"]
    #[ivars = Registered]
    struct WiredView;

    unsafe impl NSObjectProtocol for WiredView {}

    unsafe impl NSTextInputClient for WiredView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, string: &AnyObject, _range: NSRange) {
            guarded((), || self.parts().keys.insert(self, string));
        }

        #[unsafe(method(doCommandBySelector:))]
        fn do_command_by_selector(&self, selector: Sel) {
            guarded((), || self.parts().keys.command(self, selector));
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, string: &AnyObject, selected: NSRange, _range: NSRange) {
            guarded((), || self.parts().keys.set_marked(self, string, selected));
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            guarded((), || self.parts().keys.unmark(self));
        }

        #[unsafe(method(selectedRange))]
        fn selected_range(&self) -> NSRange {
            guarded(NSRange::new(NOT_FOUND, 0), || {
                self.parts().keys.marked_selection()
            })
        }

        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            guarded(NSRange::new(NOT_FOUND, 0), || self.parts().keys.marked_range())
        }

        #[unsafe(method(hasMarkedText))]
        fn has_marked_text(&self) -> bool {
            guarded(false, || self.parts().keys.has_marked())
        }

        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn attributed_substring(&self, _range: NSRange, _actual: NSRangePointer) -> Option<Retained<NSAttributedString>> {
            None
        }

        #[unsafe(method_id(validAttributesForMarkedText))]
        fn valid_attributes(&self) -> Retained<NSArray<NSString>> {
            NSArray::new()
        }

        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, _range: NSRange, _actual: NSRangePointer) -> NSRect {
            guarded(NSRect::ZERO, || KeyState::cursor_on_screen(self))
        }

        #[unsafe(method(characterIndexForPoint:))]
        fn character_index(&self, _point: NSPoint) -> NSUInteger {
            NOT_FOUND
        }
    }

    unsafe impl NSMenuItemValidation for WiredView {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(false, || context_menu::validate(self, item))
        }
    }

    impl WiredView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            guarded(true, || self.parts().appearance.theme().ground >= 1.0)
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            guarded((), || self.parts().screen.draw(self, dirty));
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            guarded(false, || {
                self.parts().metal.supported() && !self.parts().screen.picturing()
            })
        }

        #[unsafe(method(cacheDisplayInRect:toBitmapImageRep:))]
        fn cache_display(&self, rect: NSRect, bitmap: &NSBitmapImageRep) {
            guarded((), || self.parts().screen.catch_up(self));
            let _picturing = guarded(None, || Some(self.parts().screen.picture()));
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let () = unsafe { msg_send![super(self), cacheDisplayInRect: rect, toBitmapImageRep: bitmap] };
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            guarded((), || self.parts().screen.redraw_layer(self));
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || {
                self.parts().grid.layout(self);
                self.parts().screen.redraw_layer(self);
            });
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn did_move_to_window(&self) {
            guarded((), || self.parts().presence.moved_to_window(self));
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn did_change_backing(&self) {
            guarded((), || {
                self.parts().grid.layout(self);
                self.parts().screen.redraw_layer(self);
            });
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn did_change_appearance(&self) {
            guarded((), || self.parts().appearance.update_theme(self));
        }

        #[unsafe(method(viewDidUnhide))]
        fn did_unhide(&self) {
            guarded((), || self.parts().presence.unhidden(self));
        }

        #[unsafe(method(viewDidHide))]
        fn did_hide(&self) {
            guarded((), || self.parts().metal.update_surface_visibility(self));
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        // Under a full-size content titlebar the window server would otherwise take a drag here to move the window.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let accepted: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if accepted {
                guarded((), || self.parts().presence.became_first_responder(self));
            }
            accepted
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned {
                guarded((), || self.parts().presence.resigned_first_responder(self));
            }
            resigned
        }

        #[unsafe(method(keyDown:))]
        fn key_down_event(&self, event: &NSEvent) {
            if !guarded(true, || self.parts().keys.key_down(self, event)) {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        #[unsafe(method(keyUp:))]
        fn key_up_event(&self, event: &NSEvent) {
            guarded((), || self.parts().keys.key_up(self, event));
        }

        #[unsafe(method(flagsChanged:))]
        fn flags_changed_event(&self, event: &NSEvent) {
            guarded((), || self.parts().keys.flags_changed(self, event));
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down_event(&self, event: &NSEvent) {
            guarded((), || self.parts().mouse.mouse_down(self, event));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged_event(&self, event: &NSEvent) {
            guarded((), || self.parts().mouse.mouse_dragged(self, event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up_event(&self, event: &NSEvent) {
            guarded((), || self.parts().mouse.mouse_up(self, event));
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down_event(&self, event: &NSEvent) {
            if !guarded(false, || self.parts().mouse.other_button(self, event, true)) {
                // SAFETY: The superclass's implementation, which shows the context menu.
                let () = unsafe { msg_send![super(self), rightMouseDown: event] };
            }
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up_event(&self, event: &NSEvent) {
            guarded((), || {
                self.parts().mouse.other_button(self, event, false);
            });
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged_event(&self, event: &NSEvent) {
            guarded((), || self.parts().mouse.mouse_moved(self, event));
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down_event(&self, event: &NSEvent) {
            guarded((), || {
                self.parts().mouse.other_button(self, event, true);
            });
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up_event(&self, event: &NSEvent) {
            guarded((), || {
                self.parts().mouse.other_button(self, event, false);
            });
        }

        #[unsafe(method(otherMouseDragged:))]
        fn other_mouse_dragged_event(&self, event: &NSEvent) {
            guarded((), || self.parts().mouse.mouse_moved(self, event));
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved_event(&self, event: &NSEvent) {
            guarded((), || self.parts().mouse.mouse_moved(self, event));
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel_event(&self, event: &NSEvent) {
            guarded((), || self.parts().mouse.scroll_wheel(self, event));
        }

        #[unsafe(method(cursorUpdate:))]
        fn cursor_update(&self, event: &NSEvent) {
            guarded((), || {
                self.parts()
                    .mouse
                    .update_pointer(self, event.modifierFlags(), Some(event.locationInWindow()));
            });
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, _event: &NSEvent) -> Option<Retained<NSMenu>> {
            guarded(None, || Some(context_menu::build(self)))
        }

        #[unsafe(method(copy:))]
        fn copy_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.parts().process.copy_selection());
        }

        #[unsafe(method(paste:))]
        fn paste_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.parts().process.paste_from(self, &NSPasteboard::generalPasteboard());
            });
        }

        #[unsafe(method(selectAll:))]
        fn select_all_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.parts().process.select_all(self));
        }

        #[unsafe(method(termClear:))]
        fn clear_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.parts().process.clear(self));
        }

        #[unsafe(method(termNewHere:))]
        fn new_terminal_here_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                crate::host::events_host().opened(self.window_id(), crate::Opened::TerminalHere(self.cwd()));
            });
        }

        #[unsafe(method(termClosePane:))]
        fn close_pane_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                crate::host::events_host().opened(self.window_id(), crate::Opened::ClosePane(self.id()));
            });
        }

        #[unsafe(method(termDismissNotice:))]
        fn dismiss_notice_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.parts().notice.dismiss());
        }

        #[unsafe(method(termScrolled:))]
        fn scrolled_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.parts().scroller.scrolled(self));
        }

        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            guarded(NSDragOperation::None, || {
                if crate::clip::accepts(&sender.draggingPasteboard()) {
                    NSDragOperation::Copy
                } else {
                    NSDragOperation::None
                }
            })
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            guarded(false, || self.parts().process.drop_from(self, &sender.draggingPasteboard()))
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Option<Retained<NSString>> {
            Some(constant!(objc2_app_kit::NSAccessibilityTextAreaRole).retain())
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Option<Retained<NSString>> {
            guarded(None, || Some(ns(&self.label())))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<AnyObject>> {
            guarded(None, || Some(ns(Voice::text(self).text()).into()))
        }

        #[unsafe(method(accessibilityNumberOfCharacters))]
        fn accessibility_characters(&self) -> isize {
            guarded(0, || isize::try_from(Voice::text(self).length()).unwrap_or(0))
        }

        #[unsafe(method_id(accessibilitySelectedText))]
        fn accessibility_selected_text(&self) -> Option<Retained<NSString>> {
            guarded(None, || {
                Some(ns(&self.parts().process.selected_text().unwrap_or_default()))
            })
        }

        #[unsafe(method(accessibilitySelectedTextRange))]
        fn accessibility_selected_range(&self) -> NSRange {
            guarded(NSRange::new(0, 0), || {
                NSRange::new(Voice::cursor_offset(self), 0)
            })
        }

        #[unsafe(method(accessibilityVisibleCharacterRange))]
        fn accessibility_visible_range(&self) -> NSRange {
            guarded(NSRange::new(0, 0), || {
                NSRange::new(0, Voice::text(self).length())
            })
        }

        #[unsafe(method(accessibilityInsertionPointLineNumber))]
        fn accessibility_insertion_line(&self) -> isize {
            guarded(0, || Voice::cursor_line(self))
        }

        #[unsafe(method(accessibilityLineForIndex:))]
        fn accessibility_line_for_index(&self, index: isize) -> isize {
            guarded(0, || {
                let line = Voice::text(self)
                    .line_of(usize::try_from(index).unwrap_or(0));
                isize::try_from(line).unwrap_or(0)
            })
        }

        #[unsafe(method(accessibilityRangeForLine:))]
        fn accessibility_range_for_line(&self, line: isize) -> NSRange {
            guarded(NSRange::new(0, 0), || {
                let found = usize::try_from(line)
                    .ok()
                    .and_then(|line| Voice::text(self).line_range(line));
                found.map_or(NSRange::new(0, 0), |(location, length)| NSRange::new(location, length))
            })
        }

        #[unsafe(method_id(accessibilityStringForRange:))]
        fn accessibility_string_for_range(&self, range: NSRange) -> Option<Retained<NSString>> {
            guarded(None, || {
                let text = Voice::text(self)
                    .substring(range.location, range.length)?;
                Some(ns(&text))
            })
        }

        #[unsafe(method(accessibilityFrameForRange:))]
        fn accessibility_frame_for_range(&self, range: NSRange) -> NSRect {
            guarded(NSRect::ZERO, || Voice::frame_for_range(self, range))
        }
    }
);

// SAFETY: Every terminal view is a `WiredView`, which has the protocol's methods.
unsafe impl NSTextInputClient for TerminalView {}

impl WiredView {
    fn parts(&self) -> &Ivars {
        TerminalView::ivars(self)
    }
}

impl TerminalView {
    /// A session view in window `window` that starts in `cwd`, and what its pane shows: the view under its notices.
    pub fn new(
        mtm: MainThreadMarker,
        state: &State,
        window: WindowId,
        cwd: PathBuf,
    ) -> (Retained<TerminalView>, Retained<NSView>) {
        let config = crate::host::settings_host().config();
        let views = Rc::clone(&state.views);
        let id = views.open.next_id();
        let handle = Handle::new(&views.open, id, mtm);
        let size = config.face().size;
        let ivars = Ivars::new(handle, Rc::clone(&views), window, cwd, size, config.input.field).into_argument();
        let this = WiredView::alloc(mtm).set_ivars(Registered { views, id });
        // SAFETY: The terminal view's initializer, called once, with ivars given away for it.
        let this: Retained<WiredView> = unsafe { msg_send![super(this), initTermWithIvars: ivars] };
        this.setWantsLayer(true);
        if this.parts().metal.supported() {
            this.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::Never);
        }
        // Programs lay out their output for a left-to-right grid, whatever the interface language.
        this.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
        this.registerForDraggedTypes(&NSArray::from_slice(&[
            constant!(NSPasteboardTypeFileURL),
            constant!(NSPasteboardTypeString),
        ]));
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::CursorUpdate
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: A tracking area holds its owner weakly, and the view owns the area.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&area);
        this.parts().appearance.update_theme(&this);
        state.views.open.insert(id, Weak::from(&**this));
        let root = this.parts().pane.assemble(&this, mtm);
        (this.into_super(), root)
    }
}
