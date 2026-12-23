//! The buttons under a list of the settings, as macOS draws them: AppKit's own add and remove pictures in small square
//! buttons that join each other, close under the list's box.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSImage, NSImageNameAddTemplate, NSImageNameRemoveTemplate, NSStackView,
    NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
};

use ide_ui_common::constant;
use ide_ui_common::util::{fixed_size, ns, set_action};

/// The identifier of a list's box, which the buttons under it keep close to.
pub(crate) const LIST: &str = "settings.list";
const WIDTH: f64 = 24.0;
const HEIGHT: f64 = 22.0;
/// How far the buttons reach into each other, so neighbouring borders draw as one line.
const OVERLAP: f64 = -1.0;
/// The room between a list and its buttons.
const UNDER: f64 = 6.0;
/// The room between the joined buttons and the ones after them.
const APART: f64 = 8.0;

/// The button that adds to a list, or removes its selected row.
pub(crate) fn button(
    mtm: MainThreadMarker,
    add: bool,
    description: &str,
    target: &AnyObject,
    action: Sel,
) -> Retained<NSButton> {
    let name = if add {
        constant!(NSImageNameAddTemplate)
    } else {
        constant!(NSImageNameRemoveTemplate)
    };
    let image = NSImage::imageNamed(name).unwrap_or_default();
    image.setAccessibilityDescription(Some(&ns(description)));
    // SAFETY: A nil target sends nothing until `set_action` gives the button its target and action.
    let button = unsafe { NSButton::buttonWithImage_target_action(&image, None, None, mtm) };
    set_action(&button, target, action);
    button.setBezelStyle(NSBezelStyle::SmallSquare);
    button.setToolTip(Some(&ns(description)));
    ide_ui_common::util::set_label(&button, Some(description));
    button.setTranslatesAutoresizingMaskIntoConstraints(false);
    fixed_size(&button, WIDTH, HEIGHT);
    button
}

/// The row under a list: `joined` side by side as one control, then `rest` a little apart.
pub(crate) fn bar(mtm: MainThreadMarker, joined: &[&NSButton], rest: &[&NSView]) -> Retained<NSView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(OVERLAP);
    for button in joined {
        row.addArrangedSubview(button);
    }
    if let Some(last) = joined.last() {
        ide_ui_common::scale::set_room_after(&row, APART, last);
    }
    for view in rest {
        row.addArrangedSubview(view);
        ide_ui_common::scale::set_room_after(&row, APART, view);
    }
    row.into_super()
}

/// Keeps the row that follows every list in `stack`, its bar, close to the list.
pub(crate) fn attach(stack: &NSStackView) {
    let views = stack.arrangedSubviews();
    for (list, next) in views.iter().zip(views.iter().skip(1)) {
        let is_list = list.identifier().is_some_and(|id| id.to_string() == LIST);
        if is_list && next.downcast_ref::<NSStackView>().is_some() {
            ide_ui_common::scale::set_room_after(stack, UNDER, &list);
        }
    }
}
