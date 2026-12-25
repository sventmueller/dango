//! The size of the interface's text, which the user chooses in the settings: the sidebar with its symbols and the tab
//! bars take every size from it, text, symbols, rows and the room around them alike. A size in the code is drawn for
//! [`DEFAULT`]; [`scaled`] gives it at the user's size, and the setters here keep a view at it for as long as the view
//! lives, so an open window follows a change at once.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSButton, NSControl, NSControlSize, NSFont, NSImageSymbolConfiguration, NSImageView, NSLayoutConstraint,
    NSOutlineView, NSStackView, NSTableView, NSTableViewRowSizeStyle, NSTextView,
};
use objc2_foundation::{NSEdgeInsets, NSIndexSet, NSRange};

pub use crate::interface_size::{
    Aspect, DEFAULT, INTERFACE_FONT_SIZE, MAX, MIN, current, follows, keep, keep_on, scaled, set,
};
use crate::util::{is_own_symbol, symbol_at};

/// `font` at the interface size, drawn for text of [`DEFAULT`] size.
pub fn font_like(font: &NSFont) -> Retained<NSFont> {
    let descriptor = font.fontDescriptor();
    NSFont::fontWithDescriptor_size(&descriptor, scaled(font.pointSize())).unwrap_or_else(|| font.retain())
}

/// The system font of `points` at the interface size.
pub fn system(points: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize(scaled(points))
}

/// Shows `control`'s text in `base`, a font drawn for [`DEFAULT`], at the interface size, now and after a change.
pub fn set_font(control: &NSControl, base: &NSFont) {
    let base = base.retain();
    keep(control, Aspect::Font, move |control| {
        control.setFont(Some(&font_like(&base)))
    });
}

/// [`set_font`] with the system font of `points`.
pub fn set_system_font(control: &NSControl, points: f64) {
    set_font(control, &NSFont::systemFontOfSize(points));
}

/// Shows the plain text of `view` in `base`, a font drawn for [`DEFAULT`], at the interface size, now and after a change.
pub fn set_text_font(view: &NSTextView, base: &NSFont) {
    let base = base.retain();
    keep(view, Aspect::Font, move |view| view.setFont(Some(&font_like(&base))));
}

/// A borderless button with the symbol `name` at `points` at the interface size, labelled `description` for VoiceOver
/// and its tooltip, sending `action` to `target`.
pub fn symbol_button(
    mtm: MainThreadMarker,
    name: &str,
    description: &str,
    points: f64,
    target: Option<&AnyObject>,
    action: Sel,
) -> Retained<NSButton> {
    let button = crate::util::symbol_button(mtm, name, description, points, target, action);
    follow_symbol(&button, name, description, points);
    button
}

/// Keeps the symbol `name`, described as `description`, that `button` shows at `points` at the interface size.
pub fn follow_symbol(button: &NSButton, name: &str, description: &str, points: f64) {
    let (name, description) = (name.to_owned(), description.to_owned());
    keep(button, Aspect::Symbol, move |button| {
        let size = scaled(points);
        if let Some(image) = symbol_at(&name, &description, size) {
            button.setImage(Some(&image));
        }
        button.setSymbolConfiguration(Some(&symbol_configuration(size)));
    });
}

/// Keeps the SF Symbol `view` shows at `points` at the interface size.
pub fn follow_image_symbol(view: &NSImageView, points: f64) {
    keep(view, Aspect::Symbol, move |view| {
        view.setSymbolConfiguration(Some(&symbol_configuration(scaled(points))));
    });
}

/// Shows the symbol `name`, described as `description`, in `view` as large as [`crate::util::symbol`] draws it, at the
/// interface size.
pub fn follow_symbol_image(view: &NSImageView, name: &str, description: &str) {
    // An SF Symbol without a configuration has the size of text of the default size.
    let points = if is_own_symbol(name) {
        crate::style::symbol::LARGE
    } else {
        DEFAULT
    };
    let (name, description) = (name.to_owned(), description.to_owned());
    keep(view, Aspect::Symbol, move |view| {
        view.setImage(symbol_at(&name, &description, scaled(points)).as_deref());
    });
}

fn symbol_configuration(points: f64) -> Retained<NSImageSymbolConfiguration> {
    NSImageSymbolConfiguration::configurationWithPointSize_weight(
        points,
        crate::constant!(objc2_app_kit::NSFontWeightRegular),
    )
}

/// Gives `constraint` the length `base`, drawn for [`DEFAULT`], at the interface size.
pub fn follow_length(constraint: &NSLayoutConstraint, base: f64) {
    keep(constraint, Aspect::Length, move |constraint| {
        constraint.setConstant(scaled(base))
    });
}

/// Gives the rows of `table` the height `base` at the interface size, and builds its rows anew at a change, so cells
/// that take their sizes as they are made show the new ones. A source list no longer sizes its cells' text itself.
pub fn follow_rows(table: &NSTableView, base: f64) {
    table.setRowSizeStyle(NSTableViewRowSizeStyle::Custom);
    let first = Cell::new(true);
    keep(table, Aspect::Rows, move |table| {
        table.setRowHeight(scaled(base));
        if !first.replace(false) {
            table.reloadData();
        }
    });
}

/// [`follow_rows`] with the height `table` has now, AppKit's own where the code set none.
pub fn follow_row_height(table: &NSTableView) {
    follow_rows(table, table.rowHeight());
}

/// Builds the rows of `table`, whose cells take their sizes as they are made and whose delegate gives each row its
/// height, anew at a change of the interface size.
pub fn follow_row_heights(table: &NSTableView) {
    let first = Cell::new(true);
    keep(table, Aspect::Rows, move |table| {
        if !first.replace(false) {
            table.reloadData();
            let rows = usize::try_from(table.numberOfRows()).unwrap_or(0);
            if rows > 0 {
                let all = NSIndexSet::indexSetWithIndexesInRange(NSRange::new(0, rows));
                table.noteHeightOfRowsWithIndexesChanged(&all);
            }
        }
    });
}

/// Indents each level of `outline` by `base` at the interface size.
pub fn follow_indent(outline: &NSOutlineView, base: f64) {
    keep(outline, Aspect::Indent, move |outline| {
        outline.setIndentationPerLevel(scaled(base))
    });
}

/// Spaces the views of `stack` by `base` at the interface size.
pub fn follow_spacing(stack: &NSStackView, base: f64) {
    keep(stack, Aspect::Spacing, move |stack| stack.setSpacing(scaled(base)));
}

/// Keeps `base` around the views of `stack`, at the interface size.
pub fn follow_insets(stack: &NSStackView, base: NSEdgeInsets) {
    keep(stack, Aspect::Insets, move |stack| {
        stack.setEdgeInsets(NSEdgeInsets {
            top: scaled(base.top),
            left: scaled(base.left),
            bottom: scaled(base.bottom),
            right: scaled(base.right),
        });
    });
}

/// AppKit's control sizes with the height of a pop-up button's bezel at each.
const CONTROL_HEIGHTS: [(NSControlSize, f64); 4] = [
    (NSControlSize::Mini, 16.0),
    (NSControlSize::Small, 20.0),
    (NSControlSize::Regular, 24.0),
    (NSControlSize::Large, 28.0),
];

/// The control size whose bezel comes nearest to that of `base` at the interface size.
pub fn control_size(base: NSControlSize) -> NSControlSize {
    let Some(&(_, height)) = CONTROL_HEIGHTS.iter().find(|(known, _)| *known == base) else {
        return base;
    };
    let wanted = scaled(height);
    CONTROL_HEIGHTS
        .into_iter()
        .min_by(|a, b| (a.1 - wanted).abs().total_cmp(&(b.1 - wanted).abs()))
        .map_or(base, |(size, _)| size)
}

/// Keeps `control`, drawn at the control size `base` at the default interface size, at the control size nearest to it
/// at the user's; AppKit draws a bezel only in these steps, while the text inside follows the size smoothly.
pub fn follow_control_size(control: &NSControl, base: NSControlSize) {
    keep(control, Aspect::ControlSize, move |control| {
        control.setControlSize(control_size(base));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_control_steps_through_the_control_sizes_with_the_interface_size() {
        for (size, _) in CONTROL_HEIGHTS {
            assert_eq!(control_size(size), size, "the default keeps every control as it is");
        }
        set(MAX);
        assert_eq!(control_size(NSControlSize::Small), NSControlSize::Large);
        assert_eq!(control_size(NSControlSize::Regular), NSControlSize::Large);
        set(MIN);
        assert_eq!(control_size(NSControlSize::Small), NSControlSize::Mini);
        set(DEFAULT);
    }
}
