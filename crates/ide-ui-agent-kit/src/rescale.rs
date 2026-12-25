//! Overlays, popovers and sheets that stay open while the text size changes: their views are built at the size of
//! then, and [`keep`] brings the whole tree to the new one in place, so what the user typed and where the list stands
//! stays.

use std::cell::Cell;

use objc2::ClassType;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSControl, NSImageView, NSLayoutConstraint, NSProgressIndicator, NSScrollView,
    NSStackView, NSTableView, NSTextField, NSView,
};
use objc2_foundation::NSEdgeInsets;

use ide_ui_common::ui_size::{Aspect, follows};

use crate::{noted, text_size, ui};

/// Has `root` and every view below it take each text size the user chooses while `root` lives; `then` runs on it after
/// each change. A view that follows the size by itself stays as it is, and so do tables with their cells.
pub fn keep(root: &NSView, then: impl Fn(&NSView) + 'static) {
    let built = Cell::new(text_size::current());
    text_size::keep(root, Aspect::Layout, move |root| {
        let size = text_size::current();
        let before = built.replace(size);
        if before.to_bits() != size.to_bits() {
            grow(root, size / before);
            then(root);
        }
    });
}

fn grow(view: &NSView, factor: f64) {
    if view.downcast_ref::<NSTableView>().is_some() {
        return;
    }
    if let Some(stack) = view.downcast_ref::<NSStackView>() {
        grow_stack(stack, factor);
    }
    if let Some(frame) = view.downcast_ref::<NSBox>()
        && frame.boxType() == NSBoxType::Custom
    {
        frame.setCornerRadius(frame.cornerRadius() * factor);
    }
    for constraint in view.constraints().iter() {
        grow_length(&constraint, factor);
    }
    view.setNeedsDisplay(true);
    if let Some(control) = view.downcast_ref::<NSControl>() {
        // What lies below a control is AppKit's.
        return grow_control(control, factor);
    }
    if let Some(spinner) = view.downcast_ref::<NSProgressIndicator>() {
        return spinner.setControlSize(ui::spinner_size());
    }
    let children: Vec<Retained<NSView>> = match view.downcast_ref::<NSScrollView>() {
        Some(scroll) => scroll.documentView().into_iter().collect(),
        None => view.subviews().iter().collect(),
    };
    for child in &children {
        grow(child, factor);
    }
}

fn grow_control(control: &NSControl, factor: f64) {
    if let Some(points) = noted::symbol(control) {
        let points = crate::style::chat(points);
        if let Some(icon) = control.downcast_ref::<NSImageView>() {
            ui::resize_icon(icon, points);
        } else if let Some(button) = control.downcast_ref::<NSButton>() {
            ui::resize_symbol(button, points);
        }
    }
    if let Some(base) = noted::bezel(control) {
        ui::size_bezel(control, base);
    }
    if !follows(control, Aspect::Font)
        && let Some(font) = control.font()
    {
        let points = font.pointSize() * factor;
        let descriptor = font.fontDescriptor();
        control.setFont(objc2_app_kit::NSFont::fontWithDescriptor_size(&descriptor, points).as_deref());
    }
    if let Some(field) = control.downcast_ref::<NSTextField>() {
        let width = field.preferredMaxLayoutWidth();
        if width > 0.0 {
            field.setPreferredMaxLayoutWidth(width * factor);
        }
    }
}

fn grow_stack(stack: &NSStackView, factor: f64) {
    if !follows(stack, Aspect::Spacing) {
        stack.setSpacing(stack.spacing() * factor);
    }
    if !follows(stack, Aspect::Insets) {
        let room = stack.edgeInsets();
        stack.setEdgeInsets(NSEdgeInsets {
            top: room.top * factor,
            left: room.left * factor,
            bottom: room.bottom * factor,
            right: room.right * factor,
        });
    }
    for view in stack.arrangedSubviews().iter() {
        let room = stack.customSpacingAfterView(&view);
        // A view without a room of its own answers with the largest float.
        if room < f64::from(f32::MAX) {
            stack.setCustomSpacing_afterView(room * factor, &view);
        }
    }
}

/// Grows `constraint` when the code laid it out with a length: AppKit's own are of subclasses or carry an identifier,
/// and a hairline stays one.
fn grow_length(constraint: &NSLayoutConstraint, factor: f64) {
    let length = constraint.constant();
    if length.abs() > 1.0
        && constraint.class() == NSLayoutConstraint::class()
        && constraint.identifier().is_none()
        && !follows(constraint, Aspect::Length)
    {
        constraint.setConstant(length * factor);
    }
}
