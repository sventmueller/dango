//! The editor's text view: TextKit 2, with the document model following every edit it makes.

use std::ffi::c_void;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSTextContainer, NSTextContentManager, NSTextContentManagerDelegate, NSTextContentManagerEnumerationOptions,
    NSTextContentStorageDelegate, NSTextElement, NSTextStorage, NSTextStorageDelegate, NSTextStorageEditActions,
    NSTextView,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRange};

pub(crate) use file::Saved;
pub(crate) use ivars::Making;
use ivars::ViewIvars;
pub(crate) use parts::{Extra, Follower, LineDots, Parts};
#[cfg(test)]
pub(crate) use state::EditorState;
pub use state::{Kept, Neighbours, State, Then, editor_of_tab, find_editor};
pub(crate) use state::{Way, editors_in};

define_class!(
    // SAFETY: NSTextView has no subclassing requirements and `EditorTextView` does not implement Drop.
    /// The editor's text view: TextKit 2 over one document of the model, which follows every edit it makes.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorText"]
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
            self.guarded(true, || match self.ivars().folds.try_borrow() {
                Ok(folds) => folds.show(manager, element),
                Err(_) => true,
            })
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
        #[unsafe(method_id(initIdeWithContainer:ivars:))]
        fn init_with(this: Allocated<Self>, container: &NSTextContainer, ivars: *mut c_void) -> Option<Retained<Self>> {
            crate::util::guarded(None, || Some(Self::init(this, container, ivars)))
        }

        // NSTextView has its text checking controller read the text and every temporary attribute around each viewport
        // layout even with every checking type off, about a fifth of a key's main thread time; messages to none do nothing.
        #[unsafe(method(textCheckingController))]
        fn text_checking_controller(&self) -> *mut AnyObject {
            std::ptr::null_mut()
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

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            self.guarded((), || self.track_mouse());
        }

        // TextKit 2's own `textContainerOrigin` lays out the whole text on every call, and the caret asks for it at
        // every keystroke; for this view it is always the inset.
        #[unsafe(method(textContainerOrigin))]
        fn text_container_origin(&self) -> NSPoint {
            let inset = self.textContainerInset();
            NSPoint::new(inset.width, inset.height)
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
    }
);

mod around;
mod file;
mod found;
#[cfg(feature = "lsp")]
pub(crate) mod insets;
mod ivars;
mod parts;
pub(crate) mod state;
mod sync;
mod system;
