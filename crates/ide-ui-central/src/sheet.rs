//! The frame the sheets of this crate share.

use ide_ui_common::build;
use ide_ui_common::util::activate;
use ide_ui_settings::form;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSScrollView, NSView};

/// `view` in a part that scrolls and is as high as `height` where it `keeps` that, else at the most, over the buttons
/// at its `leading` and its `trailing` edge.
pub(crate) fn framed(
    mtm: MainThreadMarker,
    view: &NSView,
    (height, keeps): (f64, bool),
    leading: &[&NSView],
    trailing: &[&NSView],
) -> Retained<NSView> {
    let content = NSView::new(mtm);
    let scroll = NSScrollView::new(mtm);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    let document = ide_ui_common::util::flipped(mtm);
    document.addSubview(view);
    scroll.setDocumentView(Some(&document));
    let line = build::line(mtm);
    let spacer = build::spacer(mtm);
    let row = [leading, &[&*spacer], trailing].concat();
    let row = build::row(mtm, 8.0, &row);
    for part in [&**scroll as &NSView, &line, &row] {
        content.addSubview(part);
    }
    ide_ui_common::util::auto_layout(&[&scroll, &document, view, &line, &row]);
    let clip = scroll.contentView();
    let as_high = if keeps {
        scroll.heightAnchor().constraintEqualToConstant(height)
    } else {
        scroll.heightAnchor().constraintEqualToAnchor(&document.heightAnchor())
    };
    // Above the priority at which a window keeps its size, so the sheet grows with what it shows.
    as_high.setPriority(510.0);
    let edge = form::sheet::INSET;
    activate([
        as_high,
        scroll.heightAnchor().constraintLessThanOrEqualToConstant(height),
        scroll
            .topAnchor()
            .constraintEqualToAnchor_constant(&content.topAnchor(), 12.0),
        scroll.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
        scroll
            .trailingAnchor()
            .constraintEqualToAnchor(&content.trailingAnchor()),
        document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        document.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor()),
        view.topAnchor().constraintEqualToAnchor(&document.topAnchor()),
        view.leadingAnchor().constraintEqualToAnchor(&document.leadingAnchor()),
        view.trailingAnchor()
            .constraintEqualToAnchor(&document.trailingAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&document.bottomAnchor()),
        content
            .widthAnchor()
            .constraintEqualToConstant(form::WIDTH + 2.0 * form::MARGIN),
        line.topAnchor().constraintEqualToAnchor(&scroll.bottomAnchor()),
        line.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
        line.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
        row.topAnchor()
            .constraintEqualToAnchor_constant(&line.bottomAnchor(), 14.0),
        row.leadingAnchor()
            .constraintEqualToAnchor_constant(&content.leadingAnchor(), edge),
        row.trailingAnchor()
            .constraintEqualToAnchor_constant(&content.trailingAnchor(), -edge),
        row.bottomAnchor()
            .constraintEqualToAnchor_constant(&content.bottomAnchor(), -14.0),
    ]);
    ide_ui_common::scale::follow(&content);
    ide_ui_common::scale::keep(&document);
    content
}
