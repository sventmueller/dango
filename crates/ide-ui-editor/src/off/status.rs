//! The bar below an editor: a passing remark, such as what Vim says, and the editor's own controls, Vim's mode and the
//! indentation.

use std::time::Duration;

use ide_ui_common::{build, paint, style};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::{NSLayoutConstraintOrientation, NSLineBreakMode, NSStackViewGravity, NSView};

use crate::util::{activate, label, main_after, ns, pin_inset};
use crate::view::{EditorTextView, find_editor};

/// The bar's height in points.
pub(crate) const HEIGHT: f64 = 24.0;
/// How long a remark stays.
const NOTE: Duration = Duration::from_secs(6);

/// The bar of `view`, with a line above it.
pub(crate) fn bar(mtm: MainThreadMarker, view: &EditorTextView) -> Retained<NSView> {
    let note = label(mtm, "");
    ide_ui_common::ui_size::set_system_font(&note, style::SMALL);
    note.setTextColor(Some(&paint::text_muted()));
    note.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    note.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let stack = build::row(mtm, style::space::L, &[]);
    stack.setEdgeInsets(build::insets(0.0, 10.0, 0.0, 10.0));
    stack.addView_inGravity(&note, NSStackViewGravity::Leading);
    view.parts().status_items(view, &stack);
    let line = build::line(mtm);
    let container = NSView::new(mtm);
    container.addSubview(&line);
    container.addSubview(&stack);
    activate([
        line.leadingAnchor().constraintEqualToAnchor(&container.leadingAnchor()),
        line.trailingAnchor()
            .constraintEqualToAnchor(&container.trailingAnchor()),
        line.topAnchor().constraintEqualToAnchor(&container.topAnchor()),
    ]);
    pin_inset(&stack, &container, build::insets(1.0, 0.0, 0.0, 0.0));
    *view.ivars().around.note.borrow_mut() = Some(note);
    container
}

/// Shows `text` in the bar of `view` for a few seconds.
pub(crate) fn note(view: &EditorTextView, text: &str) {
    let shown = view.ivars().around.note.borrow().clone();
    let Some(field) = shown else { return };
    field.setStringValue(&ns(text));
    let (serial, way) = (view.ivars().serial, view.cx().way());
    let said = text.to_string();
    main_after(NOTE, move || {
        let Some(view) = way.with(|cx| find_editor(cx, serial)).flatten() else {
            return;
        };
        let shown = view.ivars().around.note.borrow().clone();
        if let Some(field) = shown
            && field.stringValue().to_string() == said
        {
            field.setStringValue(&ns(""));
        }
    });
}
