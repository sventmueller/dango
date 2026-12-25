//! The format bar a window tab shows over a Markdown document (E195): over all its panes while it is not split, where
//! they are the document and its preview; while it is, each pane shows its own below its bar.

use ide_ui_common::ground::{self, Part};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use crate::util::{activate, pin_edges, pin_sides};
use crate::window::panes::format_slot;

/// The documents' area of a window tab, below the title bar and the tab bar, which the content reaches under, so the
/// panes' bars and badges show: the format bar over all panes on top, and the view the panes fill under it.
pub(super) fn content_views(
    mtm: MainThreadMarker,
) -> (Retained<NSView>, crate::window::markdown::FormatBar, Retained<NSView>) {
    let content = NSView::new(mtm);
    let area = NSView::new(mtm);
    content.addSubview(&area);
    pin_sides(&area, &content, 0.0);
    activate([
        area.topAnchor()
            .constraintEqualToAnchor(&content.safeAreaLayoutGuide().topAnchor()),
        area.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
    ]);
    let slot = format_slot(mtm);
    let documents = NSView::new(mtm);
    for part in [&*slot, &*documents] {
        area.addSubview(part);
        pin_sides(part, &area, 0.0);
    }
    activate([
        slot.topAnchor().constraintEqualToAnchor(&area.topAnchor()),
        documents.topAnchor().constraintEqualToAnchor(&slot.bottomAnchor()),
        documents.bottomAnchor().constraintEqualToAnchor(&area.bottomAnchor()),
    ]);
    ground::lay_above(&content, &documents, Part::Documents);
    let format_bar = crate::window::markdown::FormatBar::new(mtm);
    slot.addSubview(&format_bar.view);
    pin_edges(&format_bar.view, &slot);
    (content, format_bar, documents)
}
