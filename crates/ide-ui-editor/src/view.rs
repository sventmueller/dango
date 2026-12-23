//! The editor's text view: TextKit 2, with the document model following every edit it makes.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSEvent, NSSelectionAffinity, NSTextContentManager, NSTextContentManagerDelegate,
    NSTextContentManagerEnumerationOptions, NSTextContentStorageDelegate, NSTextElement, NSTextStorage,
    NSTextStorageDelegate, NSTextStorageEditActions, NSTextView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRange, NSValue};

use ivars::ViewIvars;

define_class!(
    // SAFETY: NSTextView has no subclassing requirements and `EditorTextView` does not implement Drop.
    /// The editor's text view: TextKit 2 over one document of the model, which follows every edit it makes.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorTextView"]
    #[ivars = ViewIvars]
    pub struct EditorTextView;

    unsafe impl NSObjectProtocol for EditorTextView {}

    unsafe impl NSTextContentManagerDelegate for EditorTextView {
        #[unsafe(method(textContentManager:shouldEnumerateTextElement:options:))]
        fn should_enumerate(
            &self,
            manager: &NSTextContentManager,
            element: &NSTextElement,
            _options: NSTextContentManagerEnumerationOptions,
        ) -> bool {
            self.guarded(true, || crate::fold::shows(self, manager, element))
        }
    }

    unsafe impl NSTextContentStorageDelegate for EditorTextView {}

    unsafe impl NSTextStorageDelegate for EditorTextView {
        #[unsafe(method(textStorage:didProcessEditing:range:changeInLength:))]
        fn storage_edited(&self, storage: &NSTextStorage, mask: NSTextStorageEditActions, range: NSRange, delta: isize) {
            self.guarded((), || {
                if mask.contains(NSTextStorageEditActions::EditedCharacters) && !self.ivars().applying.get() {
                    self.follow_edit(storage, range, delta);
                }
            });
        }
    }

    impl EditorTextView {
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
            self.guarded((), || crate::predict::before_edit(self));
            if self.guarded(false, || crate::multi::insert(self, text, range)) {
                return;
            }
            let handled = self.guarded(false, || crate::editing::typed(self, text, range));
            if !handled {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), insertText: text, replacementRange: range] };
            }
            self.guarded((), || {
                if !crate::multi::replaying(self) {
                    crate::lsp::typed(self, text);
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
            self.guarded(true, || crate::excerpt::allows(self, range))
                && unsafe { msg_send![super(self), shouldChangeTextInRange: range, replacementString: text] }
        }

        #[unsafe(method(shouldChangeTextInRanges:replacementStrings:))]
        fn should_change_texts(&self, ranges: &NSArray<NSValue>, texts: Option<&NSArray<objc2_foundation::NSString>>) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            self.guarded(true, || {
                ranges
                    .iter()
                    .all(|range| range.get_range().is_none_or(|range| crate::excerpt::allows(self, range)))
            })
                && unsafe { msg_send![super(self), shouldChangeTextInRanges: ranges, replacementStrings: texts] }
        }

        #[unsafe(method(setSelectedRanges:affinity:stillSelecting:))]
        fn set_selected_ranges(&self, ranges: &NSArray<NSValue>, affinity: NSSelectionAffinity, still: bool) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setSelectedRanges: ranges, affinity: affinity, stillSelecting: still] };
            if !still {
                self.guarded((), || self.selection_moved());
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
            });
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            unsafe { msg_send![super(self), resignFirstResponder] }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let took: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if took {
                self.guarded((), || crate::host::tools().moved(self, true));
            }
            took
        }

        // NSTextView has its text checking controller read the text and every temporary attribute around each viewport
        // layout even with every checking type off, about a fifth of a key's main thread time; messages to none do nothing.
        #[unsafe(method(textCheckingController))]
        fn text_checking_controller(&self) -> *mut AnyObject {
            std::ptr::null_mut()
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
                && self.guarded(false, || ide_ui_dictation::cancel_in(self))
            {
                return;
            }
            if self.guarded(false, || {
                crate::lsp::command(self, command)
                    || crate::predict::command(self, command)
                    || crate::multi::command(self, command)
                    || crate::vim::command(self, command)
            }) {
                return;
            }
            self.guarded((), || crate::predict::before_command(self, command));
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), doCommandBySelector: command] };
            self.guarded((), || crate::lsp::after_command(self, command));
        }

        #[unsafe(method(complete:))]
        fn complete(&self, sender: Option<&AnyObject>) {
            if !self.guarded(false, || crate::lsp::complete(self)) {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), complete: sender] };
            }
        }

        #[unsafe(method(textViewportLayoutControllerDidLayout:))]
        fn viewport_did_layout(&self, controller: &AnyObject) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), textViewportLayoutControllerDidLayout: controller] };
            self.guarded((), || {
                crate::viewport::laid_out(self);
                crate::overlay::laid_out(self);
                crate::highlight::laid_out(self);
            });
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            self.guarded((), || crate::opening::fit_width_due(self));
            // SAFETY: The overridden method without arguments, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), layout] };
        }

        #[unsafe(method(viewDidEndLiveResize))]
        fn did_end_live_resize(&self) {
            // SAFETY: The overridden method without arguments, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), viewDidEndLiveResize] };
            self.guarded((), || crate::opening::resize_ended(self));
        }

        #[unsafe(method(ideFitWidthDue))]
        fn fit_width_due(&self) {
            self.guarded((), || crate::opening::fit_width_due(self));
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: objc2_foundation::NSSize) {
            let _interval = self.guarded(None, || {
                ide_ui_common::util::live::dragging(self)
                    .then(|| ide_core::signpost::begin(ide_core::signpost::name!("resize")))
            });
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), mouseMoved: event] };
            self.guarded((), || {
                crate::lsp::mouse_moved(self, event);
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
                crate::fold::click(self, point)
                    || crate::multi::option_mouse(self, event)
                    || crate::insets::click_gap(self, event)
                    || crate::lsp::command_click(self, event)
            });
            if handled {
                return;
            }
            let moved = self.guarded(None, || crate::insets::retarget(self, event));
            let event = moved.as_deref().unwrap_or(event);
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), mouseDown: event] };
        }

        #[unsafe(method(setTypingAttributes:))]
        fn set_typing_attributes(&self, attributes: &objc2_foundation::NSDictionary<objc2_foundation::NSString, AnyObject>) {
            let clean = self.guarded(None, || crate::insets::without_kern(attributes));
            let attributes = clean.as_deref().unwrap_or(attributes);
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setTypingAttributes: attributes] };
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            self.guarded((), || self.track_mouse());
        }

        #[unsafe(method(undo:))]
        fn undo(&self, sender: Option<&AnyObject>) {
            self.guarded((), || self.window_undo(objc2::sel!(undo:), sender));
        }

        #[unsafe(method(redo:))]
        fn redo(&self, sender: Option<&AnyObject>) {
            self.guarded((), || self.window_undo(objc2::sel!(redo:), sender));
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &objc2_app_kit::NSMenuItem) -> bool {
            let answer = self.guarded(None, || {
                let cx = self.cx();
                self.validate_undo(item)
                    .or_else(|| crate::whitespace::validate(cx, item))
                    .or_else(|| crate::minimap::validate(cx, item))
                    .or_else(|| crate::sticky::validate(cx, item))
                    .or_else(|| crate::line_diagnostics::validate(cx, item))
                    .or_else(|| crate::vim::validate(cx, item))
                    .or_else(|| crate::saving::validate(item))
                    .or_else(|| crate::local_history::validate(self, item))
                    .or_else(|| crate::host::tools().validate(self, item))
                    .or_else(|| crate::predict::validate(cx, self, item))
                    .or_else(|| crate::lsp::inlay::validate(self, item))
                    .or_else(|| crate::blame::validate(self, item))
                    .or_else(|| crate::markdown::validate(self, item))
                    .or_else(|| crate::structure::validate(self, item))
                    .or_else(|| crate::lsp::validate(self, item.action()))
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
            // the text itself (E235).
            let large = self.guarded(false, || self.document().is_large());
            if !large {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let () = unsafe { msg_send![super(self), scrollRangeToVisible: range] };
            }
            self.guarded((), || {
                if large {
                    crate::place::reveal_far(self, range.location);
                }
                crate::sticky::keep_clear(self, range);
            });
        }

        #[unsafe(method_id(rectsForCharacterRange:))]
        fn found_rects(&self, range: NSRange) -> Option<Retained<NSArray<NSValue>>> {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let rects: Option<Retained<NSArray<NSValue>>> = unsafe { msg_send![super(self), rectsForCharacterRange: range] };
            self.guarded(rects.clone(), || crate::insets::beside_gaps(self, range, rects?))
        }

        // TextKit 2's own `textContainerOrigin` lays out the whole text on every call, and the caret asks for it at
        // every keystroke; for this view it is always the inset.
        #[unsafe(method(textContainerOrigin))]
        fn text_container_origin(&self) -> NSPoint {
            let inset = self.textContainerInset();
            NSPoint::new(inset.width, inset.height)
        }
    }

    impl EditorTextView {
        #[unsafe(method(ideFold:))]
        fn fold_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::fold::fold_at_cursor(self));
        }

        #[unsafe(method(ideUnfold:))]
        fn unfold_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::fold::unfold_at_cursor(self));
        }

        #[unsafe(method(ideFoldAll:))]
        fn fold_all_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::fold::fold_all(self));
        }

        #[unsafe(method(ideUnfoldAll:))]
        fn unfold_all_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::fold::unfold_all(self));
        }

        #[unsafe(method(ideGrowSelection:))]
        fn grow_selection_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::structure::grow(self));
        }

        #[unsafe(method(ideShrinkSelection:))]
        fn shrink_selection_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::structure::shrink(self));
        }

        #[unsafe(method(ideAddCaretAbove:))]
        fn add_caret_above(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::multi::add_vertical(self, true));
        }

        #[unsafe(method(ideAddCaretBelow:))]
        fn add_caret_below(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::multi::add_vertical(self, false));
        }

        #[unsafe(method(ideAddNextOccurrence:))]
        fn add_next_occurrence(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::multi::add_next_occurrence(self));
        }

        #[unsafe(method(ideSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::save_soon(self));
        }

        #[unsafe(method(ideSaveAs:))]
        fn save_as_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::save_soon(self, true));
        }

        #[unsafe(method(ideToggleComment:))]
        fn toggle_comment(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::editing::toggle_comment(self));
        }

        #[unsafe(method(ideGoToLine:))]
        fn go_to_line(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::editing::go_to_line(self));
        }

        #[unsafe(method(ideMarkdown:))]
        fn markdown(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let tag = sender
                    .and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>())
                    .map_or(0, |item| item.tag());
                crate::markdown::perform(self, tag);
            });
        }

        #[unsafe(method(ideShowPreview:))]
        fn show_preview(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::host::toggle_preview(self));
        }

        #[unsafe(method(ideRevertHunk:))]
        fn revert_hunk(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::changes::revert(self));
        }

        #[unsafe(method(ideStageHunk:))]
        fn stage_hunk(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::changes::stage(self));
        }

        #[unsafe(method(ideUnstageHunk:))]
        fn unstage_hunk(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::changes::unstage(self));
        }

        #[unsafe(method(ideOpenPageInBrowserTab:))]
        fn open_page_in_browser_tab(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::host::tools().open_page(self));
        }

        #[unsafe(method(ideTestRunAtLine:))]
        fn test_run_at_line(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let line = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>()).map_or(-1, |i| i.tag());
                if let Ok(line) = usize::try_from(line) {
                    crate::host::tools().run_test(self, line, false);
                }
            });
        }

        #[unsafe(method(ideTestDebugAtLine:))]
        fn test_debug_at_line(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let line = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>()).map_or(-1, |i| i.tag());
                if let Ok(line) = usize::try_from(line) {
                    crate::host::tools().run_test(self, line, true);
                }
            });
        }

        #[unsafe(method(ideIndentMenu:))]
        fn indent_menu(&self, sender: Option<&AnyObject>) {
            self.guarded((), || crate::indent::show_menu(self, sender));
        }

        #[unsafe(method(ideSetIndent:))]
        fn set_indent(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let tag = sender
                    .and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>())
                    .map_or(0, |item| item.tag());
                crate::indent::choose(self, tag);
            });
        }

    }

    #[cfg(feature = "lsp")]
    impl EditorTextView {
        #[unsafe(method(ideBreadcrumbs))]
        fn breadcrumbs(&self) {
            self.guarded((), || crate::lsp::status::refresh(self));
        }

        #[unsafe(method(ideInlayHints))]
        fn inlay_hints(&self) {
            self.guarded((), || crate::lsp::inlay::request(self));
        }

        #[unsafe(method(ideToggleInlayHints:))]
        fn toggle_inlay_hints(&self, _sender: Option<&AnyObject>) {
            self.guarded((), crate::lsp::inlay::toggle);
        }

        #[unsafe(method(ideToggleInlayHintsLanguage:))]
        fn toggle_inlay_hints_language(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                if let Some(language) = crate::lsp::inlay::language(self) {
                    crate::lsp::inlay::toggle_language(&language);
                }
            });
        }

        #[unsafe(method(ideComplete:))]
        fn complete_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                crate::lsp::complete(self);
            });
        }

        #[unsafe(method(ideHover:))]
        fn hover_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::hover_at_cursor(self));
        }

        #[unsafe(method(ideDefinition:))]
        fn definition_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::definition(self));
        }

        #[unsafe(method(ideReferences:))]
        fn references_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::references(self));
        }

        #[unsafe(method(ideImplementation:))]
        fn implementation_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::go_to(self, crate::lsp::Goto::Implementation));
        }

        #[unsafe(method(ideTypeDefinition:))]
        fn type_definition_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::go_to(self, crate::lsp::Goto::TypeDefinition));
        }

        #[unsafe(method(ideDeclaration:))]
        fn declaration_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::go_to(self, crate::lsp::Goto::Declaration));
        }

        #[unsafe(method(ideCallHierarchy:))]
        fn call_hierarchy_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::call_hierarchy(self));
        }

        #[unsafe(method(ideTypeHierarchy:))]
        fn type_hierarchy_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::type_hierarchy(self));
        }

        #[unsafe(method(ideSymbols:))]
        fn symbols_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::symbols(self));
        }

        #[unsafe(method(ideRename:))]
        fn rename_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::rename(self));
        }

        #[unsafe(method(ideFormat:))]
        fn format_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::format(self, None));
        }

        #[unsafe(method(ideQuickFix:))]
        fn quick_fix_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                self.selection_settled();
                crate::lsp::code_actions(self, crate::lsp::ActionKind::Fixes);
            });
        }

        #[unsafe(method(ideRefactor:))]
        fn refactor_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                self.selection_settled();
                crate::lsp::code_actions(self, crate::lsp::ActionKind::Refactor);
            });
        }

        #[unsafe(method(ideSourceActions:))]
        fn source_actions(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                self.selection_settled();
                crate::lsp::code_actions(self, crate::lsp::ActionKind::Source);
            });
        }

        #[unsafe(method(ideSignatureHelp:))]
        fn signature_help_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                self.selection_settled();
                crate::lsp::signature_help(self);
            });
        }

        #[unsafe(method(ideNextProblem:))]
        fn next_problem_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::next_problem(self, true));
        }

        #[unsafe(method(idePreviousProblem:))]
        fn previous_problem_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::next_problem(self, false));
        }

        #[unsafe(method(ideLspAction:))]
        fn lsp_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::status_action(self));
        }

        #[unsafe(method(ideJumpToOffset:))]
        fn jump_to_offset(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let tag = sender
                    .and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>())
                    .map_or(0, |item| item.tag());
                crate::lsp::jump_to(self, usize::try_from(tag).unwrap_or(0));
            });
        }

        #[unsafe(method(ideHoverRest))]
        fn hover_rest(&self) {
            self.guarded((), || crate::lsp::hover_rest(self));
        }

        #[unsafe(method(ideDecorate))]
        fn decorate(&self) {
            self.guarded((), || crate::lsp::paint_due(self));
        }

        #[unsafe(method(ideActionsMoved))]
        fn actions_moved(&self) {
            self.guarded((), || crate::lsp::actions_moved(self));
        }

        #[unsafe(method(ideLspRefresh))]
        fn lsp_refresh(&self) {
            self.guarded((), || crate::lsp::refresh(self));
        }
    }

    impl EditorTextView {
        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameHover))]
        fn blame_hover(&self) {
            self.guarded((), || crate::blame::hover_rest(self));
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(ideInsets))]
        fn insets(&self) {
            self.guarded((), || crate::insets::settle(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameRest))]
        fn blame_rest(&self) {
            self.guarded((), || crate::blame::rest(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideToggleBlameAtLineEnd:))]
        fn toggle_blame_at_line_end(&self, _sender: Option<&AnyObject>) {
            self.guarded((), crate::blame::toggle_line_end);
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideToggleBlameColumn:))]
        fn toggle_blame_column(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::toggle_column(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideShowLineBlame:))]
        fn show_line_blame(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::show_for_cursor(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameCopyHash:))]
        fn blame_copy_hash(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::copy_hash(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameShowInGraph:))]
        fn blame_show_in_graph(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::show_in_graph(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameShowDiff:))]
        fn blame_show_diff(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::show_diff(self));
        }

        #[cfg(feature = "prediction")]
        #[unsafe(method(idePredict))]
        fn predict(&self) {
            self.guarded((), || crate::predict::request(self));
        }

        #[cfg(feature = "prediction")]
        #[unsafe(method(idePrediction:))]
        fn prediction(&self, sender: Option<&AnyObject>) {
            self.guarded((), || crate::predict::perform(self, sender));
        }
    }

    impl EditorTextView {
        #[unsafe(method(ideConflictDiff:))]
        fn conflict_diff(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::show_differences(self));
        }

        #[unsafe(method(ideConflictMerge:))]
        fn conflict_merge(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::merge(self));
        }

        #[unsafe(method(ideConflictLoad:))]
        fn conflict_load(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::load(self));
        }

        #[unsafe(method(ideConflictKeep:))]
        fn conflict_keep(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::keep(self));
        }

        #[unsafe(method(ideConflictSave:))]
        fn conflict_save(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::save(self));
        }

        #[unsafe(method(ideConflictClose:))]
        fn conflict_close(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::close(self));
        }

        #[unsafe(method(ideConflictNext:))]
        fn conflict_next(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::go_to_conflict(self, true));
        }

        #[unsafe(method(ideConflictPrevious:))]
        fn conflict_previous(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::go_to_conflict(self, false));
        }

        #[unsafe(method(ideGitConflictOurs:))]
        fn git_conflict_ours(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::choose_git(self, ide_document::git_conflict::Choice::Ours));
        }

        #[unsafe(method(ideGitConflictTheirs:))]
        fn git_conflict_theirs(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::choose_git(self, ide_document::git_conflict::Choice::Theirs));
        }

        #[unsafe(method(ideGitConflictBoth:))]
        fn git_conflict_both(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::choose_git(self, ide_document::git_conflict::Choice::Both));
        }

        #[unsafe(method(ideGitConflictBase:))]
        fn git_conflict_base(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::show_base(self));
        }

        #[unsafe(method(ideGitConflictResolved:))]
        fn git_conflict_resolved(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::mark_resolved(self));
        }

        #[unsafe(method(ideGitConflictDelete:))]
        fn git_conflict_delete(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::delete_file(self));
        }

        #[unsafe(method(ideConflictRecount))]
        fn conflict_recount(&self) {
            self.guarded((), || crate::conflict::recount(self));
        }

        #[unsafe(method(ideChooseEncoding:))]
        fn choose_encoding(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::encoding::choose(self));
        }

        #[unsafe(method(ideOpenWithEncoding:))]
        fn open_with_encoding(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                if let Some(charset) = crate::encoding::chosen(sender) {
                    crate::encoding::open_with(self, charset);
                }
            });
        }

        #[unsafe(method(ideConvertToUtf8:))]
        fn convert_to_utf8(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::encoding::convert_to_utf8(self));
        }

        #[unsafe(method(ideCopyLineLink:))]
        fn copy_line_link(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::permalink::copy(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameCopyLink:))]
        fn blame_copy_link(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::copy_link(self));
        }

        #[unsafe(method(ideLocalHistory:))]
        fn local_history(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::local_history::show(self));
        }

        #[unsafe(method(ideGitMarks))]
        fn git_marks(&self) {
            self.guarded((), || crate::changes::compare(self));
        }

        #[unsafe(method(ideGitHead))]
        fn git_head(&self) {
            self.guarded((), || crate::changes::reload(self, false));
        }
    }

    impl EditorTextView {
        #[unsafe(method(ideRelayoutFolds))]
        fn relayout_folds(&self) {
            self.guarded((), || crate::fold::relayout(self));
        }

        #[unsafe(method(ideToggleWrap:))]
        fn toggle_wrap(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::toggle_wrap(self));
        }

        #[unsafe(method(ideResync))]
        fn resync(&self) {
            // Not the editor's own guard: a panic here must not ask for the resync again.
            crate::util::guarded((), || self.resync_due());
        }

        #[unsafe(method(ideLayOutViewport))]
        fn lay_out_viewport(&self) {
            self.guarded((), || {
                if let Some(layout) = self.textLayoutManager() {
                    layout.textViewportLayoutController().layoutViewport();
                }
            });
        }

        #[unsafe(method(ideColorStep))]
        fn color_step(&self) {
            self.guarded((), || crate::highlight::step(self));
        }

        #[unsafe(method(ideToggleVimMode:))]
        fn toggle_vim(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::vim::toggle(self.cx()));
        }

        #[unsafe(method(ideVimClose))]
        fn vim_close(&self) {
            self.guarded((), || crate::vim::close_due(self));
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(ideToggleDiagnosticsAtLineEnd:))]
        fn toggle_line_diagnostics(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::line_diagnostics::toggle(self.cx()));
        }

        #[cfg(feature = "sticky")]
        #[unsafe(method(ideStickyRefresh))]
        fn sticky_refresh(&self) {
            self.guarded((), || crate::sticky::refresh(self));
        }

        #[cfg(feature = "sticky")]
        #[unsafe(method(ideStickyEdited))]
        fn sticky_edited(&self) {
            self.guarded((), || crate::sticky::edited(self));
        }

        #[unsafe(method(ideSelectionSettled))]
        fn selection_settled_action(&self) {
            self.guarded((), || self.selection_settled());
        }

        #[unsafe(method(ideWrapLongLines))]
        fn wrap_long_lines(&self) {
            self.guarded((), || crate::long_lines::wrap(self));
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(ideDiagnosticsRested))]
        fn diagnostics_rested(&self) {
            self.guarded((), || crate::line_diagnostics::refresh(self));
        }

        #[cfg(feature = "sticky")]
        #[unsafe(method(ideToggleStickyScroll:))]
        fn toggle_sticky(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::sticky::toggle(self.cx()));
        }

        #[cfg(feature = "minimap")]
        #[unsafe(method(ideFitMinimap))]
        fn fit_minimap(&self) {
            self.guarded((), || crate::minimap::fit(self));
        }

        #[cfg(feature = "minimap")]
        #[unsafe(method(ideToggleMinimap:))]
        fn toggle_minimap(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::minimap::toggle(self.cx()));
        }

        #[unsafe(method(ideToggleWhitespace:))]
        fn toggle_whitespace(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::whitespace::toggle(self.cx()));
        }
    }
);

mod found;
mod ivars;
mod selection;
mod sync;
pub(crate) mod system;
