//! The frame both welcome pages share: one block of a fixed width, centred in the page, with the app icon, the page's
//! title and the lines below it at its leading edge and the page's sections under them, so the block stays in place
//! whatever the page lists.

use ide_ui_common::scale;
use ide_ui_common::style::{self, space};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSFont, NSFontWeightSemibold, NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation,
    NSLayoutPriorityDefaultLow, NSLayoutPriorityRequired, NSLineBreakMode, NSScrollView, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView,
};

use crate::util::{activate, auto_layout, fixed_size, label, pin_edges};

/// The width of the page's column, which a narrower window shrinks.
const CONTENT: f64 = 560.0;

/// The room above the app icon.
const TOP: f64 = space::GROUP * 3.0;

/// The edge length of the app icon above the title.
const ICON_SIZE: f64 = 72.0;

/// The page's title, in the large weight both pages use.
pub(super) fn title(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let title = label(mtm, text);
    title.setFont(Some(&NSFont::systemFontOfSize_weight(
        style::DISPLAY,
        crate::util::constant!(NSFontWeightSemibold),
    )));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    title
}

/// The app icon, the title and the lines below it, at the block's leading edge.
pub(super) fn header(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSStackView> {
    let header = NSStackView::new(mtm);
    header.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    header.setAlignment(NSLayoutAttribute::Leading);
    header.setSpacing(space::XS);
    if let Some(icon) = NSApplication::sharedApplication(mtm).applicationIconImage() {
        let image = NSImageView::imageViewWithImage(&icon, mtm);
        crate::util::hide_from_voiceover(&image);
        image.setTranslatesAutoresizingMaskIntoConstraints(false);
        // macOS app icons keep 100 of their 1024 points clear on each side, so the visible tile starts further in.
        let margin = ICON_SIZE * 100.0 / 1024.0;
        let frame = NSView::new(mtm);
        frame.setTranslatesAutoresizingMaskIntoConstraints(false);
        frame.addSubview(&image);
        fixed_size(&image, ICON_SIZE, ICON_SIZE);
        activate([
            image.topAnchor().constraintEqualToAnchor(&frame.topAnchor()),
            image.bottomAnchor().constraintEqualToAnchor(&frame.bottomAnchor()),
            image
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&frame.leadingAnchor(), -margin),
            frame.widthAnchor().constraintEqualToConstant(ICON_SIZE - margin),
        ]);
        header.addArrangedSubview(&frame);
        scale::set_room_after(&header, space::M, &frame);
    }
    for view in views {
        give_way(view);
        header.addArrangedSubview(view);
    }
    header
}

/// Lets a long text be cut rather than widen the page.
fn give_way(view: &NSView) {
    view.setContentCompressionResistancePriority_forOrientation(
        NSLayoutPriorityDefaultLow,
        NSLayoutConstraintOrientation::Horizontal,
    );
}

/// Puts `header` and `body` into `view` in a scroll view as one block of [`CONTENT`], centred in the page's width at a
/// fixed distance from the top: the header at its leading edge, the body below it.
pub(super) fn place(view: &NSView, header: &NSStackView, body: &NSStackView) {
    let mtm = view.mtm();
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    let document = ide_ui_common::util::flipped(mtm);
    document.addSubview(header);
    document.addSubview(body);
    scroll.setDocumentView(Some(&document));
    view.addSubview(&scroll);
    auto_layout(&[&document, header, body]);
    pin_edges(&scroll, view);
    let clip = scroll.contentView();
    let width = body.widthAnchor().constraintEqualToConstant(CONTENT);
    width.setPriority(NSLayoutPriorityRequired - 1.0);
    activate([
        document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        document.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor()),
        header
            .topAnchor()
            .constraintEqualToAnchor_constant(&document.topAnchor(), TOP),
        header.leadingAnchor().constraintEqualToAnchor(&body.leadingAnchor()),
        header
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor(&body.widthAnchor()),
        body.topAnchor()
            .constraintEqualToAnchor_constant(&header.bottomAnchor(), space::GROUP * 1.5),
        body.bottomAnchor()
            .constraintEqualToAnchor_constant(&document.bottomAnchor(), -space::GROUP),
        body.centerXAnchor().constraintEqualToAnchor(&document.centerXAnchor()),
        body.leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&document.leadingAnchor(), space::GROUP),
        width,
    ]);
    scale::follow(&document);
}
