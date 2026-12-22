//! The terminal view: a layer-backed view that draws a session's screen and hands it keys, mouse, pastes and drops.

use ide_ui_common::workspace_host::WindowId;
use std::cell::RefCell;
use std::path::PathBuf;

use ide_terminal::Program;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBitmapImageRep, NSDragOperation, NSDraggingInfo, NSEvent, NSMenu, NSMenuItem, NSMenuItemValidation, NSPasteboard,
    NSPasteboardTypeFileURL, NSPasteboardTypeString, NSTextInputClient, NSTrackingArea, NSTrackingAreaOptions,
    NSUserInterfaceLayoutDirection, NSView, NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSObjectProtocol, NSPoint, NSRange, NSRangePointer, NSRect, NSSize, NSString,
    NSUInteger,
};

use super::input::KeyState;
use super::mouse::MouseState;
use crate::appearance::Appearance;
use crate::blocks::Blocks;
use crate::copy::CopyState;
use crate::field::menu::CompletionMenu;
use crate::field::raw::RawPrompt;
use crate::field::{Completer, FieldPart};
use crate::frame::Screen;
use crate::grid::Grid;
use crate::model::{self, Command, State};
use crate::scrollbar::Scroller;
use crate::session::Process;
use crate::view3d::View3d;
use ide_ui_common::util::{
    FlagGuard, Observation, guarded, item, ns, observe_window_visibility, separator, set_target,
};
use ide_ui_terminal_render::constant;
use ide_ui_terminal_render::render;
use ide_ui_terminal_render::thread::Renderer;

/// What a terminal view keeps: the parts it is made of, each of which owns its state.
pub struct Ivars {
    id: u64,
    /// The id of the window the view's tab is in.
    window: WindowId,
    pub(crate) state: State,
    pub(crate) process: Process,
    pub(crate) appearance: Appearance,
    pub(crate) screen: Screen,
    pub(crate) metal: crate::metal::Metal,
    pub(crate) grid: Grid,
    pub(crate) keys: KeyState,
    pub(crate) mouse: MouseState,
    pub(crate) parts: crate::parts::Parts,
    observers: RefCell<Vec<Observation>>,
    pub(crate) field: FieldPart,
    pub(crate) completer: Completer,
    pub(crate) menu: CompletionMenu,
    pub(crate) raw: RawPrompt,
    pub(crate) copy: CopyState,
    pub(crate) blocks: Blocks,
    pub(crate) scroller: Scroller,
    pub(crate) view3d: View3d,
}

impl Drop for Ivars {
    fn drop(&mut self) {
        self.screen.stop();
        self.observers.get_mut().clear();
        self.mouse.stop_autoscroll();
        super::forget(self.id);
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `TerminalView` does not implement Drop; its ivars do, and
    // objc2 drops them when the view is deallocated.
    /// A session's view, which draws its screen and hands the session keys, mouse, pastes and drops.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermSessionView"]
    #[ivars = Ivars]
    pub struct TerminalView;

    unsafe impl NSObjectProtocol for TerminalView {}

    unsafe impl NSTextInputClient for TerminalView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, string: &AnyObject, _range: NSRange) {
            guarded((), || self.ivars().keys.insert(self, string));
        }

        #[unsafe(method(doCommandBySelector:))]
        fn do_command_by_selector(&self, selector: Sel) {
            guarded((), || self.ivars().keys.command(self, selector));
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, string: &AnyObject, selected: NSRange, _range: NSRange) {
            guarded((), || self.ivars().keys.set_marked(self, string, selected));
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            guarded((), || self.ivars().keys.unmark(self));
        }

        #[unsafe(method(selectedRange))]
        fn selected_range(&self) -> NSRange {
            guarded(NSRange::new(super::input::NOT_FOUND, 0), || {
                self.ivars().keys.marked_selection()
            })
        }

        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            guarded(NSRange::new(super::input::NOT_FOUND, 0), || self.ivars().keys.marked_range())
        }

        #[unsafe(method(hasMarkedText))]
        fn has_marked_text(&self) -> bool {
            guarded(false, || self.ivars().keys.has_marked())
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
            super::input::NOT_FOUND
        }
    }

    unsafe impl NSMenuItemValidation for TerminalView {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(false, || self.validate(item))
        }
    }

    impl TerminalView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            guarded((), || self.ivars().screen.draw(self, dirty));
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            guarded(false, || self.ivars().metal.supported()) && !self.ivars().state.picturing.get()
        }

        #[unsafe(method(cacheDisplayInRect:toBitmapImageRep:))]
        fn cache_display(&self, rect: NSRect, bitmap: &NSBitmapImageRep) {
            guarded((), || self.ivars().screen.catch_up(self));
            let _picturing = guarded(None, || Some(FlagGuard::raise(&self.ivars().state.picturing)));
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let () = unsafe { msg_send![super(self), cacheDisplayInRect: rect, toBitmapImageRep: bitmap] };
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            guarded((), || self.ivars().screen.redraw_layer(self));
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || {
                self.ivars().grid.layout(self);
                self.ivars().screen.redraw_layer(self);
            });
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn did_move_to_window(&self) {
            guarded((), || self.moved_to_window());
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn did_change_backing(&self) {
            guarded((), || {
                self.ivars().grid.layout(self);
                self.ivars().screen.redraw_layer(self);
            });
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn did_change_appearance(&self) {
            guarded((), || self.ivars().appearance.update_theme(self));
        }

        #[unsafe(method(viewDidUnhide))]
        fn did_unhide(&self) {
            guarded((), || self.unhidden());
        }

        #[unsafe(method(viewDidHide))]
        fn did_hide(&self) {
            guarded((), || self.ivars().metal.update_surface_visibility(self));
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
                guarded((), || {
                    self.ivars().state.first_responder.set(true);
                    self.focus_changed();
                    super::host().changed(self.id(), crate::Change::Focused);
                    self.ivars().field.pass_keys(self);
                });
            }
            accepted
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned {
                guarded((), || {
                    self.ivars().state.first_responder.set(false);
                    self.ivars().keys.discard_marked(self);
                    self.focus_changed();
                });
            }
            resigned
        }

        #[unsafe(method(keyDown:))]
        fn key_down_event(&self, event: &NSEvent) {
            if !guarded(true, || self.ivars().keys.key_down(self, event)) {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        #[unsafe(method(keyUp:))]
        fn key_up_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().keys.key_up(self, event));
        }

        #[unsafe(method(flagsChanged:))]
        fn flags_changed_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().keys.flags_changed(self, event));
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().mouse.mouse_down(self, event));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().mouse.mouse_dragged(self, event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().mouse.mouse_up(self, event));
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down_event(&self, event: &NSEvent) {
            if !guarded(false, || self.ivars().mouse.other_button(self, event, true)) {
                // SAFETY: The superclass's implementation, which shows the context menu.
                let () = unsafe { msg_send![super(self), rightMouseDown: event] };
            }
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up_event(&self, event: &NSEvent) {
            guarded((), || {
                self.ivars().mouse.other_button(self, event, false);
            });
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().mouse.mouse_moved(self, event));
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down_event(&self, event: &NSEvent) {
            guarded((), || {
                self.ivars().mouse.other_button(self, event, true);
            });
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up_event(&self, event: &NSEvent) {
            guarded((), || {
                self.ivars().mouse.other_button(self, event, false);
            });
        }

        #[unsafe(method(otherMouseDragged:))]
        fn other_mouse_dragged_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().mouse.mouse_moved(self, event));
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().mouse.mouse_moved(self, event));
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel_event(&self, event: &NSEvent) {
            guarded((), || self.ivars().mouse.scroll_wheel(self, event));
        }

        #[unsafe(method(cursorUpdate:))]
        fn cursor_update(&self, event: &NSEvent) {
            guarded((), || {
                self.ivars()
                    .mouse
                    .update_pointer(self, event.modifierFlags(), Some(event.locationInWindow()));
            });
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, _event: &NSEvent) -> Option<Retained<NSMenu>> {
            guarded(None, || Some(self.context_menu()))
        }

        #[unsafe(method(copy:))]
        fn copy_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ivars().process.copy_selection());
        }

        #[unsafe(method(paste:))]
        fn paste_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.ivars().process.paste_from(self, &NSPasteboard::generalPasteboard());
            });
        }

        #[unsafe(method(selectAll:))]
        fn select_all_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ivars().process.select_all(self));
        }

        #[unsafe(method(termClear:))]
        fn clear_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ivars().process.clear(self));
        }

        #[unsafe(method(termNewHere:))]
        fn new_terminal_here_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                super::host().opened(self.window_id(), super::Opened::TerminalHere(self.cwd()));
            });
        }

        #[unsafe(method(termClosePane:))]
        fn close_pane_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                super::host().opened(self.window_id(), super::Opened::ClosePane(self.id()));
            });
        }

        #[unsafe(method(termDismissNotice:))]
        fn dismiss_notice_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(notice) = self.ivars().parts.notice_built() {
                    notice.hide();
                }
            });
        }

        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            guarded(NSDragOperation::None, || {
                if super::clip::accepts(&sender.draggingPasteboard()) {
                    NSDragOperation::Copy
                } else {
                    NSDragOperation::None
                }
            })
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            guarded(false, || self.ivars().process.drop_from(self, &sender.draggingPasteboard()))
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
            guarded(None, || Some(ns(self.ivars().screen.text(self).text()).into()))
        }

        #[unsafe(method(accessibilityNumberOfCharacters))]
        fn accessibility_characters(&self) -> isize {
            guarded(0, || isize::try_from(self.ivars().screen.text(self).length()).unwrap_or(0))
        }

        #[unsafe(method_id(accessibilitySelectedText))]
        fn accessibility_selected_text(&self) -> Option<Retained<NSString>> {
            guarded(None, || {
                Some(ns(&self.ivars().process.selected_text().unwrap_or_default()))
            })
        }

        #[unsafe(method(accessibilitySelectedTextRange))]
        fn accessibility_selected_range(&self) -> NSRange {
            guarded(NSRange::new(0, 0), || {
                NSRange::new(self.ivars().screen.cursor_offset(self), 0)
            })
        }

        #[unsafe(method(accessibilityVisibleCharacterRange))]
        fn accessibility_visible_range(&self) -> NSRange {
            guarded(NSRange::new(0, 0), || {
                NSRange::new(0, self.ivars().screen.text(self).length())
            })
        }

        #[unsafe(method(accessibilityInsertionPointLineNumber))]
        fn accessibility_insertion_line(&self) -> isize {
            guarded(0, || self.ivars().screen.cursor_line())
        }

        #[unsafe(method(accessibilityLineForIndex:))]
        fn accessibility_line_for_index(&self, index: isize) -> isize {
            guarded(0, || {
                let line = self
                    .ivars()
                    .screen
                    .text(self)
                    .line_of(usize::try_from(index).unwrap_or(0));
                isize::try_from(line).unwrap_or(0)
            })
        }

        #[unsafe(method(accessibilityRangeForLine:))]
        fn accessibility_range_for_line(&self, line: isize) -> NSRange {
            guarded(NSRange::new(0, 0), || {
                let found = usize::try_from(line)
                    .ok()
                    .and_then(|line| self.ivars().screen.text(self).line_range(line));
                found.map_or(NSRange::new(0, 0), |(location, length)| NSRange::new(location, length))
            })
        }

        #[unsafe(method_id(accessibilityStringForRange:))]
        fn accessibility_string_for_range(&self, range: NSRange) -> Option<Retained<NSString>> {
            guarded(None, || {
                let text = self
                    .ivars()
                    .screen
                    .text(self)
                    .substring(range.location, range.length)?;
                Some(ns(&text))
            })
        }

        #[unsafe(method(accessibilityFrameForRange:))]
        fn accessibility_frame_for_range(&self, range: NSRange) -> NSRect {
            guarded(NSRect::ZERO, || self.ivars().screen.frame_for_range(self, range))
        }
    }
);

/// The server terminals a view is joined to, as [`TerminalView::joined`] reports them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Joined {
    pub server: Option<u64>,
    pub remote: Option<u64>,
}

impl TerminalView {
    /// A session view in window `window` that starts in `cwd`, and what its pane shows: the view under its notices.
    pub fn new(mtm: MainThreadMarker, window: WindowId, cwd: PathBuf) -> (Retained<TerminalView>, Retained<NSView>) {
        let config = super::host().config();
        let id = super::next_id();
        let ivars = Ivars {
            id,
            window,
            state: State::default(),
            process: Process::new(cwd),
            appearance: Appearance::new(config.face().size),
            screen: Screen::default(),
            metal: crate::metal::Metal::new(),
            grid: Grid::default(),
            keys: KeyState::default(),
            mouse: MouseState::default(),
            parts: crate::parts::Parts::default(),
            observers: RefCell::new(vec![]),
            field: FieldPart::new(id, config.input.field),
            completer: Completer::default(),
            menu: CompletionMenu::default(),
            raw: RawPrompt::default(),
            copy: CopyState::default(),
            blocks: Blocks::default(),
            scroller: Scroller::default(),
            view3d: View3d::default(),
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setWantsLayer(true);
        if this.ivars().metal.supported() {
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
        this.ivars().appearance.update_theme(&this);
        super::register(&this);
        let root = this.ivars().parts.assemble(&this, mtm);
        (this, root)
    }

    /// The number the app's registry of terminal views keeps the view under.
    pub fn id(&self) -> u64 {
        self.ivars().id
    }

    /// The id of the window the view's tab is in.
    pub fn window_id(&self) -> WindowId {
        self.ivars().window
    }

    /// Whether the view runs a command of its own rather than the login shell, so that its end stays to be read.
    pub fn runs_command(&self) -> bool {
        self.ivars().process.runs_command()
    }

    /// The times from a key to the frame that showed after it, in microseconds, since this was asked last; empty
    /// where the view draws with Core Graphics.
    pub fn take_latencies(&self) -> Vec<u32> {
        self.ivars()
            .metal
            .with_renderer(Renderer::take_latencies)
            .unwrap_or_default()
    }

    /// Counts the next frame towards the latencies as if a key had just been pressed, for the bench.
    pub fn mark_key(&self) {
        self.ivars().metal.with_renderer(Renderer::key_pressed);
    }

    /// Opens the find bar (F104), or puts the keyboard back into it.
    pub fn open_find(&self) {
        self.ivars().parts.find_bar(self).open();
    }

    /// Closes the find bar, ends the search and gives the keyboard back to the terminal.
    pub fn end_find(&self) {
        if let Some(find) = self.ivars().parts.find_built() {
            find.close();
        }
        self.with_session(ide_terminal::Session::end_find);
        if let Some(window) = self.window() {
            window.makeFirstResponder(Some(self));
        }
        self.ivars().screen.refresh(self, true);
    }

    /// Opens the find bar with `text` and shows its first match, as typing it would.
    pub fn search_for(&self, text: &str) {
        let parts = &self.ivars().parts;
        let find = parts.find_bar(self);
        find.open();
        find.set_pattern(text);
        parts.find_step(self, None);
    }

    /// Steps to the next or previous match while the find bar is open, as ⌘G and ⇧⌘G do.
    pub fn find_again(&self, forward: bool) {
        self.ivars().parts.find_step(self, Some(forward));
    }

    /// Scrolls to the prompt `step` prompts away (F80); whether the view moved.
    pub fn jump_to_prompt(&self, step: isize) -> bool {
        let moved = self
            .with_session(|session| session.jump_to_prompt(step))
            .unwrap_or(false);
        if moved {
            self.ivars().screen.refresh(self, true);
        }
        moved
    }

    /// Runs `program` instead of the login shell; before `spawn`.
    pub fn set_program(&self, program: Program) {
        self.ivars().process.set_program(program);
    }

    /// Joins terminal `id` of the app's server when the view starts, as a restored view does; before `spawn`.
    pub fn rejoin(&self, id: u64) {
        self.ivars().process.rejoin(id);
    }

    /// Names the terminal in the server of a remote workspace's host that the view runs in; before `spawn`.
    pub fn set_remote_name(&self, name: u64) {
        self.ivars().process.set_remote_name(name);
    }

    /// Which server terminal the view shows: the app's server's id while its program runs there, and the name in
    /// the server of a remote workspace's host, for joining it again.
    pub fn joined(&self) -> Joined {
        let process = &self.ivars().process;
        Joined {
            server: process.server_terminal(),
            remote: process.remote_name(),
        }
    }

    /// The working directory the shell last reported, else the one it started in.
    pub fn cwd(&self) -> PathBuf {
        self.ivars().process.cwd()
    }

    fn context_menu(&self) -> Retained<NSMenu> {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        for entry in model::menu() {
            match entry {
                Some((title, command)) => {
                    let entry = item(mtm, title, Some(action(command)), "");
                    set_target(&entry, self);
                    menu.addItem(&entry);
                }
                None => menu.addItem(&separator(mtm)),
            }
        }
        let added = super::host().context_items(self.id());
        if !added.is_empty() {
            menu.addItem(&separator(mtm));
        }
        for added in added {
            let entry = item(mtm, &added.title, Some(added.action), "");
            entry.setTag(isize::try_from(self.id()).unwrap_or(-1));
            menu.addItem(&entry);
        }
        menu
    }

    fn validate(&self, item: &NSMenuItem) -> bool {
        let Some(command) = item.action().and_then(command) else {
            return true;
        };
        let process = &self.ivars().process;
        let selection = command == Command::Copy && process.selected_text().is_some();
        model::enabled(command, process.started(), selection, || {
            super::clip::accepts(&NSPasteboard::generalPasteboard())
        })
    }

    /// Takes up the settings again after the file changed: face, size, colours.
    pub fn apply_config(&self) {
        let ivars = self.ivars();
        ivars.appearance.reload();
        ivars.appearance.update_theme(self);
        ivars.grid.layout(self);
        ivars.screen.refresh(self, true);
    }

    /// The size the text is drawn at, in points.
    pub fn font_size(&self) -> f64 {
        self.ivars().appearance.size()
    }

    /// Draws with fonts of `size` points from now on, which changes the cells and so the grid.
    pub fn set_font_size(&self, size: f64) {
        if !self.ivars().appearance.set_size(size) {
            return;
        }
        self.ivars().grid.layout(self);
        self.ivars().screen.refresh(self, true);
    }

    /// Columns and lines of the grid, once the view has its size.
    pub fn grid(&self) -> Option<(u16, u16)> {
        self.ivars().state.size.get().map(|size| (size.columns, size.lines))
    }

    /// The cell metrics, for turning positions into cells.
    pub(crate) fn metrics(&self) -> render::Metrics {
        self.ivars().appearance.fonts(self).metrics
    }

    fn moved_to_window(&self) {
        let ivars = self.ivars();
        ivars.observers.borrow_mut().clear();
        let Some(window) = self.window() else {
            ivars.screen.stop_blinking();
            ivars.screen.pause_frames();
            ivars.metal.update_surface_visibility(self);
            return;
        };
        let view = Weak::from(self);
        let recheck = move || {
            if let Some(view) = view.load() {
                view.focus_changed();
                view.ivars().screen.occlusion_changed(&view);
            }
        };
        *ivars.observers.borrow_mut() = observe_window_visibility(&window, recheck);
        ivars.appearance.update_theme(self);
        ivars.grid.layout(self);
        self.focus_changed();
        ivars.screen.occlusion_changed(self);
        // A view that moves into a window already in front, as a workspace switch in full screen does, hears of no
        // change of the window's visibility, and the window may become its tab group's selected one only after the move.
        let id = self.id();
        ide_ui_common::util::main_soon(move || {
            if let Some(view) = crate::find(id) {
                view.focus_changed();
                view.ivars().screen.occlusion_changed(&view);
            }
        });
    }

    fn unhidden(&self) {
        let ivars = self.ivars();
        ivars.metal.update_surface_visibility(self);
        if !ivars.metal.supported() && ivars.state.stale.get() {
            ivars.screen.refresh(self, true);
        }
        let Some(window) = self.window() else { return };
        let idle = window.firstResponder().is_none_or(|responder| {
            let window_itself: &AnyObject = &window;
            let responder: &AnyObject = &responder;
            std::ptr::eq(responder, window_itself)
                || responder
                    .downcast_ref::<NSView>()
                    .is_some_and(NSView::isHiddenOrHasHiddenAncestor)
        });
        if idle {
            window.makeFirstResponder(Some(self));
        }
    }

    fn focus_changed(&self) {
        let ivars = self.ivars();
        let state = &ivars.state;
        if state.size_waits.get() {
            ivars.grid.layout(self);
        }
        let focused = state.first_responder.get() && self.window().is_some_and(|w| w.isKeyWindow());
        if state.focused.replace(focused) == focused {
            return;
        }
        state.cursor_off.set(false);
        self.with_session(|session| session.focus(focused));
        ivars.screen.refresh(self, false);
        crate::secure::refresh();
    }
}

/// The action of the menu item for `command`.
fn action(command: Command) -> Sel {
    match command {
        Command::Copy => sel!(copy:),
        Command::Paste => sel!(paste:),
        Command::SelectAll => sel!(selectAll:),
        Command::Clear => sel!(termClear:),
        Command::NewTerminalHere => sel!(termNewHere:),
        Command::ClosePane => sel!(termClosePane:),
    }
}

/// The command a menu item's `action` stands for.
fn command(action: Sel) -> Option<Command> {
    [
        Command::Copy,
        Command::Paste,
        Command::SelectAll,
        Command::Clear,
        Command::NewTerminalHere,
        Command::ClosePane,
    ]
    .into_iter()
    .find(|&command| self::action(command) == action)
}

#[cfg(feature = "selftest")]
mod selftest_probe;
