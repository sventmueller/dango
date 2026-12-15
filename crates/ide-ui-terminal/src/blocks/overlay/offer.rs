//! The offer at a failed block (E348): a small button at the right of the block's last line that types the
//! suggested command into the input, which the user then runs or not.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSColor, NSFont};
use objc2_foundation::NSPoint;
use splat_i18n::t;

use super::super::finished::Offer;
use super::{BlockOverlay, chip_origin, rounded};
use ide_ui_common::util::{borderless_button, ns};

/// The offer's button, hidden until there is one.
pub(super) fn button(mtm: MainThreadMarker) -> Retained<NSButton> {
    let button = borderless_button(mtm, "", None, sel!(termBlockOffer:));
    button.setFont(Some(&NSFont::systemFontOfSize(ide_ui_common::style::SMALL)));
    button.setToolTip(Some(&ns(t("In die Eingabe übernehmen, ohne es auszuführen"))));
    rounded(&button, &NSColor::controlAccentColor().colorWithAlphaComponent(0.18));
    button.setHidden(true);
    button
}

impl BlockOverlay {
    /// Shows `offer` at its block while the block is in view, else nothing.
    pub(crate) fn show_offer(&self, offer: Option<&Offer>) {
        let ivars = self.ivars();
        if ivars.offered.borrow().as_ref() != offer {
            *ivars.offered.borrow_mut() = offer.cloned();
            if let Some(offer) = offer {
                ivars.offer.setTitle(&ns(&format!(" {} ", offer.title())));
                ivars.offer.sizeToFit();
            }
        }
        let origin = offer.and_then(|offer| self.offer_origin(offer.block));
        let button = &ivars.offer;
        match origin {
            Some(origin) => {
                if button.frame().origin != origin {
                    button.setFrameOrigin(origin);
                }
                if button.isHidden() {
                    button.setHidden(false);
                }
            }
            None if !button.isHidden() => button.setHidden(true),
            None => {}
        }
    }

    /// Where the offer for block `id` goes: at the right of its last line in view, or of its prompt while collapsed.
    fn offer_origin(&self, id: u64) -> Option<NSPoint> {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let block = shown.blocks.iter().find(|block| block.block.id == id)?;
        let line = if block.folded {
            block.prompt_line.unwrap_or(block.lines.0)
        } else {
            block.lines.1
        };
        let size = ivars.offer.frame().size;
        Some(chip_origin(
            self.bounds().size.width,
            size,
            self.line_top(line),
            ivars.cell_height.get(),
        ))
    }

    /// Types the offered command into the input of the overlay's terminal.
    pub(super) fn accept_offer(&self) {
        if let Some(view) = crate::find(self.ivars().view) {
            view.ivars().blocks.accept_offer(&view);
        }
    }
}
