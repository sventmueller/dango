//! The editor with what surrounds it: blame column, line numbers, minimap, Sticky Scroll, the status bar, the bar about
//! its file and, where every editor has its own, a Markdown document's format bar with the room for a view beside it.

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::{NSScrollView, NSSplitView, NSSplitViewDividerStyle, NSView};

use crate::util::{activate, auto_layout, pin_sides};
use crate::view::EditorTextView;
use crate::{ruler, status};

/// The scroll view with the columns beside it, the bars above and the status bar below.
pub(super) fn editor_container(
    mtm: MainThreadMarker,
    scroll: &NSScrollView,
    view: &EditorTextView,
) -> (Retained<NSView>, Retained<ruler::LineNumbers>) {
    let container = NSView::new(mtm);
    let bar = crate::held::conflict::Bar::new(mtm);
    let status = status::bar(mtm, view);
    let own = crate::host::style()
        .own_format_bar
        .then(|| own_parts(mtm, view, &container));
    let body = own.as_ref().map_or(&container, |(_, body, _)| body);
    let (column, gutter) = ruler::column(mtm, view);
    let extras = view.parts().extras();
    let before = extras.iter().find_map(|extra| extra.left_column(scroll, view));
    let after = extras.iter().find_map(|extra| extra.right_column(scroll, view));
    for part in [after.as_deref(), before.as_deref(), Some(&*column), Some(scroll)]
        .into_iter()
        .flatten()
    {
        body.addSubview(part);
    }
    container.addSubview(&status);
    container.addSubview(bar.view());
    let top_lines = extras.iter().find_map(|extra| extra.top_lines(scroll, view));
    if let Some(top_lines) = &top_lines {
        body.addSubview(top_lines);
    }
    crate::scrolling::follow(scroll, view);
    #[cfg(feature = "syntax")]
    crate::structure::follow_theme(view);
    auto_layout(&[bar.view(), &column, scroll, &status]);
    for part in [&before, &after, &top_lines].into_iter().flatten() {
        auto_layout(&[part]);
    }
    pin_sides(bar.view(), &container, 0.0);
    pin_sides(&status, &container, 0.0);
    activate([status.bottomAnchor().constraintEqualToAnchor(&container.bottomAnchor())]);
    let (top, bottom) = if let Some((format, body, split)) = &own {
        activate([
            format.topAnchor().constraintEqualToAnchor(&container.topAnchor()),
            bar.view().topAnchor().constraintEqualToAnchor(&format.bottomAnchor()),
            split.topAnchor().constraintEqualToAnchor(&bar.view().bottomAnchor()),
            split.bottomAnchor().constraintEqualToAnchor(&status.topAnchor()),
        ]);
        (body.topAnchor(), body.bottomAnchor())
    } else {
        activate([bar.view().topAnchor().constraintEqualToAnchor(&container.topAnchor())]);
        (bar.view().bottomAnchor(), status.topAnchor())
    };
    // Code and its line numbers stay left to right in a right-to-left interface; the bars around follow it.
    let row: Vec<&NSView> = [before.as_deref(), Some(&*column), Some(scroll), after.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let mut left = body.leftAnchor();
    for part in &row {
        activate([
            part.leftAnchor().constraintEqualToAnchor(&left),
            part.topAnchor().constraintEqualToAnchor(&top),
            part.bottomAnchor().constraintEqualToAnchor(&bottom),
        ]);
        left = part.rightAnchor();
    }
    activate([left.constraintEqualToAnchor(&body.rightAnchor())]);
    if let Some(top_lines) = &top_lines {
        activate([
            top_lines.leftAnchor().constraintEqualToAnchor(&body.leftAnchor()),
            top_lines.rightAnchor().constraintEqualToAnchor(&scroll.rightAnchor()),
            top_lines.topAnchor().constraintEqualToAnchor(&top),
        ]);
    }
    let height = status.heightAnchor().constraintEqualToConstant(status::HEIGHT);
    ide_ui_common::ui_size::follow_length(&height, status::HEIGHT);
    height.setActive(true);
    let width = column.widthAnchor().constraintEqualToConstant(0.0);
    width.setActive(true);
    gutter.set_width_constraint(width);
    *view.ivars().around.bar.borrow_mut() = Some(bar);
    (container, gutter)
}

/// The format bar of `view` in `container`, the view that holds its text and the split around that.
fn own_parts(
    mtm: MainThreadMarker,
    view: &EditorTextView,
    container: &NSView,
) -> (Retained<NSView>, Retained<NSView>, Retained<NSSplitView>) {
    let format = crate::markdown::FormatBar::new(mtm);
    let body = NSView::new(mtm);
    let split = NSSplitView::new(mtm);
    split.setVertical(true);
    split.setDividerStyle(NSSplitViewDividerStyle::Thin);
    split.addSubview(&body);
    container.addSubview(&format.view);
    container.addSubview(&split);
    auto_layout(&[&split]);
    pin_sides(&format.view, container, 0.0);
    pin_sides(&split, container, 0.0);
    *view.ivars().around.split.borrow_mut() = Some(Weak::from(&*split));
    let bar = format.view.clone();
    *view.ivars().around.format.borrow_mut() = Some(format);
    (bar, body, split)
}

/// Shows `beside` to the right of the text of `view`, half as wide as both, or takes away what showed there.
pub(crate) fn set_beside(view: &EditorTextView, beside: Option<&NSView>) {
    let Some(split) = view.ivars().around.split.borrow().as_ref().and_then(Weak::load) else {
        return;
    };
    for old in split.subviews().iter().skip(1) {
        old.removeFromSuperview();
    }
    let Some(beside) = beside else {
        split.adjustSubviews();
        return;
    };
    beside.setTranslatesAutoresizingMaskIntoConstraints(true);
    split.addSubview(beside);
    split.adjustSubviews();
    let width = split.frame().size.width;
    split.setPosition_ofDividerAtIndex((width / 2.0).round(), 0);
}
