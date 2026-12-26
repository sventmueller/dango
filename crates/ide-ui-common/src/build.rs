//! The pieces every view is built from: rows, columns, buttons with a title, wrapping labels, lines and spinners. Each
//! comes at the size it is asked for; a gap given as [`Follow`] keeps to the user's interface size.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSBezelStyle, NSBox, NSBoxType, NSButton, NSControl, NSControlSize,
    NSLayoutAttribute, NSLayoutConstraintOrientation, NSMenuItem, NSProgressIndicator, NSProgressIndicatorStyle,
    NSStackView, NSTextField, NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSEdgeInsets, NSSize};

use crate::util::{ns, set_action};
use crate::{constant, style, ui_size};

/// A gap drawn for the default interface size that keeps to the user's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follow(pub f64);

/// The room between two views of a stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gap {
    Fixed(f64),
    Following(f64),
}

impl From<f64> for Gap {
    fn from(points: f64) -> Gap {
        Gap::Fixed(points)
    }
}

impl From<Follow> for Gap {
    fn from(Follow(points): Follow) -> Gap {
        Gap::Following(points)
    }
}

/// A stack with AppKit's own spacing and alignment, which keeps a frame until its owner constrains it.
#[expect(clippy::disallowed_methods, reason = "every other view gets its stack from here")]
pub(crate) fn plain_stack(
    mtm: MainThreadMarker,
    orientation: NSUserInterfaceLayoutOrientation,
) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(orientation);
    stack
}

fn stack(
    mtm: MainThreadMarker,
    orientation: NSUserInterfaceLayoutOrientation,
    alignment: NSLayoutAttribute,
    gap: Gap,
    views: &[&NSView],
) -> Retained<NSStackView> {
    let stack = plain_stack(mtm, orientation);
    stack.setAlignment(alignment);
    match gap {
        Gap::Fixed(points) => stack.setSpacing(points),
        Gap::Following(points) => ui_size::follow_spacing(&stack, points),
    }
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    for view in views {
        stack.addArrangedSubview(view);
    }
    stack
}

/// `views` side by side, centred on one line.
pub fn row(mtm: MainThreadMarker, gap: impl Into<Gap>, views: &[&NSView]) -> Retained<NSStackView> {
    let across = NSUserInterfaceLayoutOrientation::Horizontal;
    stack(mtm, across, NSLayoutAttribute::CenterY, gap.into(), views)
}

/// `views` one below the other from the leading edge, each at its own width.
pub fn column(mtm: MainThreadMarker, gap: impl Into<Gap>, views: &[&NSView]) -> Retained<NSStackView> {
    let down = NSUserInterfaceLayoutOrientation::Vertical;
    stack(mtm, down, NSLayoutAttribute::Leading, gap.into(), views)
}

pub fn add_full_width(stack: &NSStackView, view: &NSView) {
    stack.addArrangedSubview(view);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.widthAnchor()
        .constraintEqualToAnchor(&stack.widthAnchor())
        .setActive(true);
}

/// Takes every view out of `stack`.
pub fn clear(stack: &NSStackView) {
    for view in stack.arrangedSubviews().iter() {
        stack.removeArrangedSubview(&view);
        view.removeFromSuperview();
    }
}

/// A view that takes the room left in a row.
pub fn spacer(mtm: MainThreadMarker) -> Retained<NSView> {
    let view = NSView::new(mtm);
    view.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    view.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    view
}

/// Has `view` keep its own width in a row rather than stretch.
pub fn hug(view: &NSView) {
    view.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    view.setContentCompressionResistancePriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
}

pub fn insets(top: f64, left: f64, bottom: f64, right: f64) -> NSEdgeInsets {
    NSEdgeInsets {
        top,
        left,
        bottom,
        right,
    }
}

/// `points` on all four sides.
pub fn even_insets(points: f64) -> NSEdgeInsets {
    insets(points, points, points, points)
}

pub fn fixed_width(view: &NSView, width: f64) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.widthAnchor().constraintEqualToConstant(width).setActive(true);
}

pub fn fixed_height(view: &NSView, height: f64) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.heightAnchor().constraintEqualToConstant(height).setActive(true);
}

/// A button titled `title` in AppKit's own look, which sends `action` to `target`.
#[expect(clippy::disallowed_methods, reason = "every other view gets its buttons from here")]
pub fn button(mtm: MainThreadMarker, title: &str, target: &AnyObject, action: Sel) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, target, action);
    button
}

/// A [`button`] that sends `action` along the responder chain, to whoever answers it there.
#[expect(clippy::disallowed_methods, reason = "every other view gets its buttons from here")]
pub fn chain_button(mtm: MainThreadMarker, title: &str, action: Sel) -> Retained<NSButton> {
    // SAFETY: A nil target sends the action along the responder chain, where only an object that answers it gets it.
    unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, Some(action), mtm) }
}

/// A [`button`] that always has the bezel of a push button, whatever its height.
pub fn push_button(mtm: MainThreadMarker, title: &str, target: &AnyObject, action: Sel) -> Retained<NSButton> {
    let button = button(mtm, title, target, action);
    button.setBezelStyle(NSBezelStyle::Push);
    button
}

/// A [`push_button`] in the small size, with the small system font.
pub fn small_button(mtm: MainThreadMarker, title: &str, target: &AnyObject, action: Sel) -> Retained<NSButton> {
    let button = push_button(mtm, title, target, action);
    button.setControlSize(NSControlSize::Small);
    button.setFont(Some(&style::small_system()));
    button
}

/// A checkbox without a target, which only keeps its state for whoever reads it.
pub fn checkbox(mtm: MainThreadMarker, title: &str) -> Retained<NSButton> {
    // SAFETY: It has neither a target nor an action.
    unsafe { NSButton::checkboxWithTitle_target_action(&ns(title), None, None, mtm) }
}

/// A label that wraps.
#[expect(
    clippy::disallowed_methods,
    reason = "every other view gets its wrapping labels from here"
)]
pub fn wrapping(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    NSTextField::wrappingLabelWithString(&ns(text), mtm)
}

/// A thin line between two parts.
pub fn line(mtm: MainThreadMarker) -> Retained<NSBox> {
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    line.setTranslatesAutoresizingMaskIntoConstraints(false);
    line
}

/// A box without a title or margins, which shows only the fill, border and corners it is given.
pub fn bare_box(mtm: MainThreadMarker) -> Retained<NSBox> {
    let frame = NSBox::new(mtm);
    frame.setBoxType(NSBoxType::Custom);
    frame.setTitlePosition(NSTitlePosition::NoTitle);
    frame.setContentViewMargins(NSSize::ZERO);
    frame.setTranslatesAutoresizingMaskIntoConstraints(false);
    frame
}

/// A spinning progress indicator that hides while it stands still.
pub fn spinner(mtm: MainThreadMarker, size: NSControlSize) -> Retained<NSProgressIndicator> {
    let spinner = NSProgressIndicator::new(mtm);
    spinner.setStyle(NSProgressIndicatorStyle::Spinning);
    spinner.setControlSize(size);
    spinner.setIndeterminate(true);
    spinner.setDisplayedWhenStopped(false);
    spinner.setTranslatesAutoresizingMaskIntoConstraints(false);
    spinner
}

/// A bar that fills as work goes on, or runs through it while nobody knows how much is left.
pub fn progress_bar(mtm: MainThreadMarker) -> Retained<NSProgressIndicator> {
    let bar = NSProgressIndicator::new(mtm);
    bar.setStyle(NSProgressIndicatorStyle::Bar);
    bar.setTranslatesAutoresizingMaskIntoConstraints(false);
    bar
}

/// Has `spinner` turn, or stand still.
pub fn spin(spinner: &NSProgressIndicator, turning: bool) {
    if turning {
        // SAFETY: The sender may be nil.
        unsafe { spinner.startAnimation(None) };
    } else {
        // SAFETY: The sender may be nil.
        unsafe { spinner.stopAnimation(None) };
    }
}

/// Makes `view` one element for VoiceOver, read as `summary`.
pub fn group(view: &NSView, summary: &str) {
    view.setAccessibilityElement(true);
    view.setAccessibilityRole(Some(constant!(NSAccessibilityGroupRole)));
    view.setAccessibilityLabel(Some(&ns(summary)));
}

/// The tag of the control or menu item that sent an action, or -1.
pub fn tag_of(sender: Option<&AnyObject>) -> isize {
    let Some(sender) = sender else { return -1 };
    if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
        return item.tag();
    }
    sender.downcast_ref::<NSControl>().map_or(-1, |control| control.tag())
}

/// The place in a list that the tag of the control or menu item that sent an action counts.
pub fn place_of(sender: Option<&AnyObject>) -> Option<usize> {
    usize::try_from(tag_of(sender)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_number_is_a_fixed_gap_and_follow_keeps_to_the_interface_size() {
        assert_eq!(Gap::from(8.0), Gap::Fixed(8.0));
        assert_eq!(Gap::from(Follow(8.0)), Gap::Following(8.0));
    }

    #[test]
    fn an_action_without_a_sender_has_no_tag() {
        assert_eq!(tag_of(None), -1);
        assert_eq!(place_of(None), None);
    }
}
