//! The rows of the panel's list, a session with its circle, green while it is open, its title and age, and the small
//! views other panels borrow.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSColor, NSImageSymbolConfiguration, NSImageView, NSLayoutConstraintOrientation, NSLineBreakMode, NSTableCellView,
    NSTextField, NSView,
};

use ide_ui_common::build;
use ide_ui_common::constant;
use ide_ui_common::paint;
use ide_ui_common::ui_size::{scaled, system};
use ide_ui_common::util::{activate, label, symbol};

/// A label of `text` in the small secondary font.
pub fn small_label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let label = label(mtm, text);
    label.setFont(Some(&crate::style::small()));
    label.setTextColor(Some(&paint::text_muted()));
    label
}

fn icon(mtm: MainThreadMarker, name: &str, points: f64, color: &NSColor) -> Retained<NSImageView> {
    let view = NSImageView::new(mtm);
    view.setImage(symbol(name, "").as_deref());
    view.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(
        scaled(points),
        constant!(objc2_app_kit::NSFontWeightRegular),
    )));
    view.setContentTintColor(Some(color));
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    view
}

pub(crate) struct Look<'a> {
    /// Whether the session is open in a tab: a green circle in front, else an empty one.
    pub(crate) open: bool,
    pub(crate) title: &'a str,
    pub(crate) dim: bool,
    /// The quieter text at the end.
    pub(crate) detail: &'a str,
    /// A symbol after the title, such as a bookmark.
    pub(crate) badge: Option<(&'a str, Retained<NSColor>)>,
}

/// The size of the circle in front of a session.
const DOT_POINTS: f64 = 7.0;

/// A row of the panel's list, at the interface size; the list builds its rows anew when that changes.
pub(super) fn cell(mtm: MainThreadMarker, look: &Look<'_>) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let title = label(mtm, look.title);
    title.setFont(Some(&system(crate::style::BODY)));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let color = if look.dim { paint::text_muted() } else { paint::text() };
    title.setTextColor(Some(&color));
    title.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
    let detail = small_label(mtm, look.detail);
    detail.setFont(Some(&system(crate::style::SMALL)));
    detail.setTextColor(Some(&paint::text_faint()));
    detail.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    detail.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    let dot = if look.open {
        icon(mtm, "circle.fill", DOT_POINTS, &paint::green())
    } else {
        icon(mtm, "circle", DOT_POINTS, &paint::text_faint())
    };
    let badge = look.badge.as_ref().map(|(name, color)| icon(mtm, name, 9.0, color));
    let spacer = build::spacer(mtm);
    let mut views: Vec<&NSView> = vec![&dot, &title];
    if let Some(badge) = &badge {
        views.push(badge);
    }
    views.extend([&*spacer, &*detail as &NSView]);
    let stack = build::row(mtm, scaled(ide_ui_common::style::space::S), &views);
    cell.addSubview(&stack);
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&title)) };
    activate([
        stack
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
        stack.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor()),
        stack.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    Retained::into_super(cell)
}
