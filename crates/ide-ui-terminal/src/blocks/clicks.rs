//! What clicks on the block overlay do: its header, its gutter and the lines of folded blocks, and its buttons.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSButton, NSEvent, NSView};
use objc2_foundation::{NSObjectProtocol, NSRect};
use splat_i18n::t;

use crate::held::blocks::overlay::{BlockOverlay, contains};
use ide_ui_common::util::guarded;

define_class!(
    // SAFETY: `BlockOverlay` has no subclassing requirements and `ClickableOverlay` does not implement Drop.
    /// The block overlay with what its clicks do in the terminal view whose id it keeps.
    #[unsafe(super(BlockOverlay, NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermBlockOverlay"]
    #[ivars = u64]
    struct ClickableOverlay;

    unsafe impl NSObjectProtocol for ClickableOverlay {}

    impl ClickableOverlay {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            guarded((), || self.clicked(event));
        }

        #[unsafe(method(termBlockCopy:))]
        fn copy_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let copied = self.with_hovered(|view, id| view.copy_block_output(Some(id))).unwrap_or(false);
                if copied && let Some(button) = sender.and_then(|sender| sender.downcast_ref::<NSButton>()) {
                    ide_ui_common::util::acknowledge(button, "checkmark", t("Kopiert"));
                }
            });
        }

        #[unsafe(method(termBlockSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.with_hovered(|view, id| view.save_block_output(Some(id)));
            });
        }

        #[unsafe(method(termBlockFold:))]
        fn fold_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.with_hovered(|view, id| view.toggle_block(Some(id)));
            });
        }

        #[unsafe(method(termBlockOffer:))]
        fn offer_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.accept_offer());
        }
    }
);

/// The overlay for terminal view `view`, as big as `frame`.
pub(super) fn overlay(mtm: MainThreadMarker, view: u64, frame: NSRect) -> Retained<BlockOverlay> {
    let this = ClickableOverlay::alloc(mtm).set_ivars(view);
    // SAFETY: NSView's designated initializer, called once on the newly allocated object.
    let this: Retained<ClickableOverlay> = unsafe { msg_send![super(this), initWithFrame: frame] };
    this.into_super()
}

impl ClickableOverlay {
    /// A click on the header jumps to its command, one in the gutter selects the block there, and one on the line of a
    /// folded block's hidden lines unfolds it.
    fn clicked(&self, event: &NSEvent) {
        let local = self.convertPoint_fromView(event.locationInWindow(), None);
        let ivars = BlockOverlay::ivars(self);
        if let Some(id) = self.chip_block(local) {
            if let Some(view) = crate::find(*self.ivars()) {
                view.toggle_block(Some(id));
            }
            return;
        }
        let id = if !ivars.header.isHidden() && contains(ivars.header.frame(), local) {
            ivars.shown.borrow().sticky.as_ref().map(|sticky| sticky.block.id)
        } else {
            self.gutter_block(local.y)
        };
        if let (Some(id), Some(view)) = (id, crate::find(*self.ivars())) {
            view.select_block(Some(id));
        }
    }

    fn with_hovered<R>(&self, f: impl FnOnce(&crate::TerminalView, u64) -> R) -> Option<R> {
        let id = BlockOverlay::ivars(self).hover.get()?;
        let view = crate::find(*self.ivars())?;
        Some(f(&view, id))
    }

    /// Types the offered command into the input of the overlay's terminal.
    fn accept_offer(&self) {
        if let Some(view) = crate::find(*self.ivars()) {
            view.ivars().blocks.accept_offer(&view);
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
