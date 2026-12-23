//! The lines of an overlay's list its frame shows by itself.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView};
use splat_i18n::t;

use crate::ui;

/// The width a wrapping text gets in the card.
pub(crate) const TEXT_WIDTH: f64 = 500.0;

/// The identifier of a head over rows, by which the search tells it from them.
pub(crate) const HEADING: &str = "IDEOverlayHeading";

/// A line of text in the secondary colour.
pub(crate) fn text(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    let view = ui::wrapping(
        mtm,
        text,
        &crate::style::body(),
        &NSColor::secondaryLabelColor(),
        TEXT_WIDTH,
    );
    crate::ui::view(&view)
}

/// A spinner and "Lädt …", while an answer is on its way.
pub(crate) fn waiting(mtm: MainThreadMarker) -> Retained<NSView> {
    let spinner = ui::spinner(mtm);
    let label = ui::label(mtm, t("Lädt …"), &crate::style::body(), &NSColor::secondaryLabelColor());
    crate::ui::view(&ui::row(mtm, 8.0, &[&spinner, &label]))
}
