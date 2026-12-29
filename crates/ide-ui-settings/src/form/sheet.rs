//! The frame of a sheet with fields: its window, as high as what it shows, and a grid of titles with a field each.

use ide_ui_common::style::space;
use ide_ui_common::ui_size::{self, Aspect};
use ide_ui_common::util::{label, ns};
use ide_ui_common::{build, paint};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSGridCellPlacement, NSGridRowAlignment, NSGridView, NSLineBreakMode, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};

/// The width of a field.
pub const FIELD: f64 = 300.0;
/// The width of the sheet's content, and the room around it.
pub const WIDTH: f64 = 440.0;
pub const INSET: f64 = 20.0;
/// The width of a field beside the titles of an [`even_grid`].
pub const ENTRY: f64 = 290.0;

pub fn window(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH + 2.0 * INSET, 300.0));
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { window.setReleasedWhenClosed(false) };
    window
}

/// Makes `window` as high as its `content`, its top staying where it is.
pub fn fit(window: &NSWindow, content: &NSView) {
    content.layoutSubtreeIfNeeded();
    let size = content.fittingSize();
    let before = window.frame();
    let mut frame = window.frameRectForContentRect(NSRect::new(NSPoint::new(0.0, 0.0), size));
    frame.origin.x = before.origin.x;
    frame.origin.y = before.origin.y + before.size.height - frame.size.height;
    window.setFrame_display(frame, true);
}

/// Takes the sheet `window` off its parent.
pub fn end(window: &NSWindow) {
    if let Some(parent) = window.sheetParent() {
        parent.endSheet(window);
    }
    window.orderOut(None);
}

/// An empty grid for titles with a field beside each.
pub fn grid(mtm: MainThreadMarker) -> Retained<NSGridView> {
    let grid = NSGridView::gridViewWithNumberOfColumns_rows(2, 0, mtm);
    ui_size::keep(&*grid, Aspect::Spacing, |grid| {
        grid.setRowSpacing(ui_size::scaled(space::L));
        grid.setColumnSpacing(ui_size::scaled(space::M));
    });
    grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
    grid.columnAtIndex(0).setXPlacement(NSGridCellPlacement::Trailing);
    grid.columnAtIndex(1).setXPlacement(NSGridCellPlacement::Leading);
    grid
}

/// A [`grid`] whose titles take the same width as in every other one, so several of them line up in a sheet.
pub fn even_grid(mtm: MainThreadMarker) -> Retained<NSGridView> {
    let grid = grid(mtm);
    ui_size::keep(&*grid, Aspect::Layout, |grid| {
        grid.columnAtIndex(0)
            .setWidth(ui_size::scaled(WIDTH - ENTRY - space::M));
    });
    grid
}

/// Adds `view` titled `words` as the last row of `grid`.
pub fn add_line(grid: &NSGridView, words: &str, view: &NSView) {
    let title = label(grid.mtm(), words);
    title.setTextColor(Some(&paint::text_muted()));
    title.setToolTip(Some(&ns(words)));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    build::hug(&title);
    let views: [&NSView; 2] = [&title, view];
    grid.addRowWithViews(&NSArray::from_slice(&views));
}
