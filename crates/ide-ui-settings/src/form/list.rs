//! A list of the settings in a group's box: rows without stripes, the column titles inside the rounded corners.

use ide_ui_common::source::{TableRows, TableSource};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSLineBreakMode, NSScrollView, NSTableCellView, NSTableColumn, NSTableView,
    NSTableViewColumnAutoresizingStyle, NSTableViewStyle, NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{RADIUS, WIDTH};

/// The identifier of a list's box, which the buttons under it keep close to.
pub(crate) const LIST: &str = "settings.list";
use ide_ui_common::util::{activate, fixed_size, label, ns};

/// A list `height` tall with the columns `columns`, titles and widths, the last one taking the room left, showing
/// `rows` of `owner`. The second view is the list's box, which goes into the page.
pub(crate) fn table<T: ClassType + 'static>(
    mtm: MainThreadMarker,
    owner: &T,
    rows: TableRows<T>,
    columns: &[(&str, f64)],
    height: f64,
) -> (Retained<NSTableView>, Retained<NSView>) {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height));
    let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), frame);
    table.setStyle(NSTableViewStyle::FullWidth);
    table.setColumnAutoresizingStyle(NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle);
    for (n, (title, width)) in columns.iter().enumerate() {
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns(&n.to_string()));
        column.setTitle(&ns(title));
        column.setWidth(*width);
        table.addTableColumn(&column);
    }
    table.setBackgroundColor(&NSColor::clearColor());
    table.setAllowsEmptySelection(true);
    table.setAccessibilityLabel(columns.first().map(|(title, _)| ns(title)).as_deref());
    TableSource::attach(&table, owner, rows);
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&table));
    table.sizeLastColumnToFit();
    fixed_size(&scroll, WIDTH, height);
    // A box does not clip what it holds, and the column titles would stand out of its rounded corners.
    scroll.setWantsLayer(true);
    if let Some(layer) = scroll.layer() {
        layer.setCornerRadius(RADIUS);
        layer.setMasksToBounds(true);
    }
    let list = super::boxed(mtm, &scroll);
    list.setIdentifier(Some(&ns(LIST)));
    (table, list.into_super())
}

/// Rows of `owner`, `count` of them, whose cells show the `text` of a row and a column, the column's identifier its
/// index.
pub(crate) fn text_rows<T: 'static>(
    count: impl Fn(&T, &NSTableView) -> usize + 'static,
    text: impl Fn(&T, &NSTableView, usize, usize) -> Option<String> + 'static,
) -> TableRows<T> {
    TableRows::new(count, move |owner, table, column, row| {
        let index: usize = column?.identifier().to_string().parse().ok()?;
        Some(cell(table.mtm(), &text(owner, table, row, index)?))
    })
}

/// A list's cell showing `text` in the middle of its row's height, cut in the middle when it does not fit, at the
/// interface size.
pub(crate) fn cell(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    let cell = plain_cell(mtm, text);
    ide_ui_common::scale::follow(&cell);
    cell
}

/// [`cell`] at the default size, as the widths of a list's columns are given.
pub(crate) fn plain_cell(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let field = label(mtm, text);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    field.setToolTip(Some(&ns(text)));
    field.setContentCompressionResistancePriority_forOrientation(
        250.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    cell.addSubview(&field);
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&field)) };
    field.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        field
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
        field
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -2.0),
        field.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    cell.into_super()
}
