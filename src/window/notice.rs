//! A short note at the foot of the tab area that goes away by itself, such as how many documents came back after a
//! crash; VoiceOver reads it out when it shows.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSBox, NSBoxType, NSImageView, NSStackView, NSTextField, NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSObjectNSDelayedPerforming, NSSize};

use crate::util::{activate, ns, symbol};
use ide_ui_common::ui_size::{self, scaled};
use ide_ui_common::{paint, scale};

/// How far the note keeps from the foot, above an editor's status line.
const BOTTOM: f64 = 40.0;
/// How long the note stays, in seconds.
const SHOWN: f64 = 8.0;

/// The note that showed last and what it says.
#[derive(Default)]
pub(super) struct Notice(RefCell<Option<(Retained<NSBox>, String)>>);

impl Notice {
    /// Shows `text` at the foot of `over`, in front of what it holds, until it goes by itself.
    pub(super) fn show(&self, mtm: MainThreadMarker, over: &NSView, text: &str) {
        let note = show(mtm, over, text);
        *self.0.borrow_mut() = Some((note, text.to_string()));
    }

    /// What the note says, while it shows.
    #[cfg(feature = "selftest")]
    pub(super) fn shown(&self) -> Option<String> {
        let notice = self.0.borrow();
        let (note, text) = notice.as_ref()?;
        // SAFETY: Asking for the superview only reads; the note is alive as it is held here.
        unsafe { note.superview() }.map(|_| text.clone())
    }
}

/// Shows `text` at the foot of `over`, in front of what it holds, until it goes by itself; the top is the place of an
/// editor's bar about its file.
fn show(mtm: MainThreadMarker, over: &NSView, text: &str) -> Retained<NSBox> {
    let note = NSBox::new(mtm);
    note.setBoxType(NSBoxType::Custom);
    note.setTitlePosition(NSTitlePosition::NoTitle);
    note.setCornerRadius(8.0);
    note.setBorderWidth(1.0);
    note.setBorderColor(&paint::border());
    note.setFillColor(&paint::window());
    note.setContentViewMargins(NSSize::new(scaled(12.0), scaled(6.0)));
    let label = NSTextField::labelWithString(&ns(text), mtm);
    ui_size::set_system_font(&label, ide_ui_common::style::LABEL);
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setSpacing(ide_ui_common::style::space::S);
    if let Some(image) = symbol("arrow.counterclockwise", "") {
        let icon = NSImageView::imageViewWithImage(&image, mtm);
        ui_size::follow_symbol_image(&icon, "arrow.counterclockwise", "");
        icon.setContentTintColor(Some(&paint::text_muted()));
        stack.addArrangedSubview(&icon);
    }
    stack.addArrangedSubview(&label);
    scale::follow(&stack);
    if let Some(content) = note.contentView() {
        content.addSubview(&stack);
        crate::util::pin_edges(&stack, &content);
    }
    over.addSubview(&note);
    note.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        note.bottomAnchor()
            .constraintEqualToAnchor_constant(&over.bottomAnchor(), -scaled(BOTTOM)),
        note.centerXAnchor().constraintEqualToAnchor(&over.centerXAnchor()),
    ]);
    announce(mtm, text);
    // SAFETY: `removeFromSuperview` takes no argument, so the nil object is never read; the run loop keeps the note
    // alive until then.
    unsafe { note.performSelector_withObject_afterDelay(sel!(removeFromSuperview), None, SHOWN) };
    note
}

pub(crate) use ide_ui_common::panel::announce;
