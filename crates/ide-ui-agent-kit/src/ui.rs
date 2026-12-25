//! Small building blocks of the agent tab's cards and bars.

use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{ClassType, MainThreadMarker, Message};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSBezelStyle, NSBox, NSBoxType, NSButton, NSColor, NSControl,
    NSControlSize, NSFont, NSImageScaling, NSImageSymbolConfiguration, NSImageView, NSLayoutAttribute,
    NSLayoutConstraint, NSLayoutConstraintOrientation, NSLayoutRelation, NSLineBreakMode, NSMenuItem,
    NSProgressIndicator, NSProgressIndicatorStyle, NSStackView, NSStackViewDistribution, NSTextField, NSTitlePosition,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSEdgeInsets, NSSize};

use crate::style::chat;
use crate::text_size::keep;
use ide_ui_common::constant;
use ide_ui_common::paint;
use ide_ui_common::ui_size::Aspect;
use ide_ui_common::util::{activate, fixed_size, ns, pin_edges, pin_inset, set_action, symbol};

pub use crate::decoded::{Pictures, show_decoded};

/// The tag of the control or menu item that sent an action.
pub fn tag(sender: Option<&AnyObject>) -> isize {
    let Some(sender) = sender else { return -1 };
    if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
        return item.tag();
    }
    sender.downcast_ref::<NSControl>().map_or(-1, |control| control.tag())
}

/// A label on one line, cut at its end when it does not fit.
pub fn label(mtm: MainThreadMarker, text: &str, font: &NSFont, color: &NSColor) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&ns(text), mtm);
    field.setFont(Some(font));
    field.setTextColor(Some(color));
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
    field
}

/// A label that wraps at `width`.
pub fn wrapping(
    mtm: MainThreadMarker,
    text: &str,
    font: &NSFont,
    color: &NSColor,
    width: f64,
) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    field.setFont(Some(font));
    field.setTextColor(Some(color));
    field.setPreferredMaxLayoutWidth(width.max(40.0));
    field.setSelectable(true);
    field
}

/// Has the wrapping label `field` break its lines at the width its constraints give it, in place of a fixed one.
pub fn wrap_at_own_width(field: &NSTextField) {
    field.setPreferredMaxLayoutWidth(ide_ui_common::style::space::NONE);
    field.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
}

fn stack(mtm: MainThreadMarker, orientation: NSUserInterfaceLayoutOrientation, spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(orientation);
    stack.setSpacing(chat(spacing));
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    stack
}

/// Views side by side, centred on one line, `spacing` apart at the text size of now.
pub fn row(mtm: MainThreadMarker, spacing: f64, views: &[&NSView]) -> Retained<NSStackView> {
    let stack = stack(mtm, NSUserInterfaceLayoutOrientation::Horizontal, spacing);
    stack.setAlignment(NSLayoutAttribute::CenterY);
    for view in views {
        stack.addArrangedSubview(view);
    }
    stack
}

/// Views one below the other, each as wide as the column, `spacing` apart at the text size of now.
pub fn column(mtm: MainThreadMarker, spacing: f64, views: &[&NSView]) -> Retained<NSStackView> {
    let stack = stack(mtm, NSUserInterfaceLayoutOrientation::Vertical, spacing);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setDistribution(NSStackViewDistribution::Fill);
    for view in views {
        add_full_width(&stack, view);
    }
    stack
}

/// Adds `view` to the vertical `stack`, as wide as the stack.
pub fn add_full_width(stack: &NSStackView, view: &NSView) {
    stack.addArrangedSubview(view);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.widthAnchor()
        .constraintEqualToAnchor(&stack.widthAnchor())
        .setActive(true);
}

/// A view that takes the room left in a row.
pub fn spacer(mtm: MainThreadMarker) -> Retained<NSView> {
    let view = NSView::new(mtm);
    view.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    view.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    view
}

/// Keeps the views of `stack` `spacing` apart at the text size the user chose.
pub fn keep_spacing(stack: &NSStackView, spacing: f64) {
    keep(stack, Aspect::Spacing, move |stack| stack.setSpacing(chat(spacing)));
}

/// Keeps `padding` around the views of `stack` at the text size the user chose.
pub fn keep_insets(stack: &NSStackView, padding: NSEdgeInsets) {
    keep(stack, Aspect::Insets, move |stack| {
        stack.setEdgeInsets(chat_insets(padding))
    });
}

/// Keeps `constraint` at `points` at the text size the user chose.
pub fn keep_length(constraint: &NSLayoutConstraint, points: f64) {
    keep(constraint, Aspect::Length, move |constraint| {
        constraint.setConstant(chat(points));
    });
}

/// Pins `view` into `container` with `padding` around it, at the text size the user chose.
pub fn keep_padded(view: &NSView, container: &NSView, padding: NSEdgeInsets) {
    hold_padding(&pin_inset(view, container, padding), padding);
}

/// Keeps `pins`, in the order of [`pin_inset`], at `padding`.
fn hold_padding(pins: &[Retained<NSLayoutConstraint>; 4], padding: NSEdgeInsets) {
    let lengths = [padding.left, -padding.right, padding.top, -padding.bottom];
    for (pin, length) in pins.iter().zip(lengths) {
        keep_length(pin, length);
    }
}

/// [`framed`] for a box that outlives a change of the text size, whose padding and corners follow it.
pub fn framed_kept(
    mtm: MainThreadMarker,
    content: &NSView,
    border: &NSColor,
    fill: Option<&NSColor>,
    radius: f64,
    padding: NSEdgeInsets,
) -> Retained<NSBox> {
    let (frame, pins) = boxed(mtm, content, border, fill);
    keep(&*frame, Aspect::Layout, move |frame| {
        frame.setCornerRadius(chat(radius))
    });
    hold_padding(&pins, padding);
    frame
}

/// `content` in a rounded box with a 1-point border, `padding` points inside at the text size of now.
pub fn framed(
    mtm: MainThreadMarker,
    content: &NSView,
    border: &NSColor,
    fill: Option<&NSColor>,
    radius: f64,
    padding: NSEdgeInsets,
) -> Retained<NSBox> {
    let (frame, pins) = boxed(mtm, content, border, fill);
    frame.setCornerRadius(chat(radius));
    for (pin, length) in pins
        .iter()
        .zip([padding.left, -padding.right, padding.top, -padding.bottom])
    {
        pin.setConstant(chat(length));
    }
    frame
}

/// `content` in a box with a 1-point border, and what pins it inside, in the order of [`pin_inset`].
fn boxed(
    mtm: MainThreadMarker,
    content: &NSView,
    border: &NSColor,
    fill: Option<&NSColor>,
) -> (Retained<NSBox>, [Retained<NSLayoutConstraint>; 4]) {
    let frame = NSBox::new(mtm);
    frame.setBoxType(NSBoxType::Custom);
    frame.setTitlePosition(NSTitlePosition::NoTitle);
    frame.setBorderWidth(1.0);
    frame.setBorderColor(border);
    let fill = fill.map_or_else(NSColor::clearColor, |c| c.retain());
    frame.setFillColor(&fill);
    frame.setContentViewMargins(NSSize::new(0.0, 0.0));
    frame.setTranslatesAutoresizingMaskIntoConstraints(false);
    let inner = NSView::new(mtm);
    frame.setContentView(Some(&inner));
    // The box would place its content view by autoresizing offsets taken from its first frames, which are stale
    // when the card is measured; pinned, the box is exactly as tall as its content.
    pin_edges(&inner, &frame);
    inner.addSubview(content);
    let pins = pin_inset(content, &inner, insets(0.0, 0.0, 0.0, 0.0));
    (frame, pins)
}

/// The side of a picture's tile at the default text size, about as large as in Claude's app.
const TILE: f64 = 76.0;
const TILE_PADDING: f64 = 6.0;
const TILE_RADIUS: f64 = 10.0;

/// The side of a picture's tile at the text size of now.
pub fn tile() -> f64 {
    chat(TILE)
}

/// The pixels that cover a tile on a Retina display at the largest text size the settings offer.
const TILE_FIT: splat_decoder::Fit = splat_decoder::Fit {
    width: 282,
    height: 282,
    side: splat_decoder::SHOWN_SIDE,
};

/// A picture as a tile showing it, named `name`, that opens it large on a click, with `remove` in its corner if it
/// can be dropped.
pub fn picture_tile(
    mtm: MainThreadMarker,
    data: &Arc<[u8]>,
    name: &str,
    remove: Option<&NSButton>,
    pictures: &Pictures,
) -> Retained<NSView> {
    let view = NSImageView::new(mtm);
    show_decoded(mtm, &view, data, TILE_FIT, Some(pictures));
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    view.setAccessibilityElement(false);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    let tile = framed(
        mtm,
        &view,
        &paint::border(),
        Some(&paint::raised()),
        TILE_RADIUS,
        insets(TILE_PADDING, TILE_PADDING, TILE_PADDING, TILE_PADDING),
    );
    let side = self::tile();
    fixed_size(&tile, side, side);
    let Some(inner) = tile.contentView() else {
        return Retained::into_super(tile);
    };
    let enlarge = super::enlarge::button(mtm, name, data);
    inner.addSubview(&enlarge);
    pin_edges(&enlarge, &inner);
    if let Some(remove) = remove {
        inner.addSubview(remove);
        remove.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            remove
                .topAnchor()
                .constraintEqualToAnchor_constant(&tile.topAnchor(), chat(3.0)),
            remove
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&tile.trailingAnchor(), -chat(3.0)),
        ]);
    }
    Retained::into_super(tile)
}

pub fn insets(top: f64, left: f64, bottom: f64, right: f64) -> NSEdgeInsets {
    NSEdgeInsets {
        top,
        left,
        bottom,
        right,
    }
}

/// `padding` at the text size of now.
pub fn chat_insets(padding: NSEdgeInsets) -> NSEdgeInsets {
    insets(
        chat(padding.top),
        chat(padding.left),
        chat(padding.bottom),
        chat(padding.right),
    )
}

/// A thin line across a box.
pub fn separator(mtm: MainThreadMarker) -> Retained<NSBox> {
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    line.setTranslatesAutoresizingMaskIntoConstraints(false);
    line
}

/// An SF Symbol at `points`, tinted `color`.
pub fn icon(
    mtm: MainThreadMarker,
    name: &str,
    description: &str,
    points: f64,
    color: &NSColor,
) -> Retained<NSImageView> {
    let view = NSImageView::new(mtm);
    view.setImage(symbol(name, description).as_deref());
    resize_icon(&view, points);
    view.setContentTintColor(Some(color));
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    view
}

/// A small bordered push button that sends `action` with `tag` to `target`.
pub fn button(mtm: MainThreadMarker, title: &str, target: &AnyObject, action: Sel, tag: isize) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, target, action);
    button.setTag(tag);
    button.setBezelStyle(NSBezelStyle::Push);
    size_control(&button, NSControlSize::Small);
    button
}

/// Gives `control`, drawn in the size `base`, the control size and the font that go with the user's text size.
pub fn size_control(control: &NSControl, base: NSControlSize) {
    size_bezel(control, base);
    let points = NSFont::systemFontSizeForControlSize(base);
    control.setFont(Some(&NSFont::systemFontOfSize(crate::style::chat(points))));
}

/// Gives `control`, drawn in the size `base`, the control size that goes with the user's text size.
pub fn size_bezel(control: &NSControl, base: NSControlSize) {
    crate::noted::note_bezel(control, base);
    control.setControlSize(crate::style::chat_control_size(base));
}

/// Draws the symbol of `icon` at `points`, as [`icon`] does.
pub fn resize_icon(icon: &NSImageView, points: f64) {
    crate::noted::note_symbol(icon, points / chat(1.0));
    icon.setSymbolConfiguration(Some(&regular(points)));
}

/// Draws the symbol of `button` at `points`, as [`symbol_button`] does.
pub fn resize_symbol(button: &NSButton, points: f64) {
    crate::noted::note_symbol(button, points / chat(1.0));
    ide_ui_common::util::size_symbol(button, points);
}

fn regular(points: f64) -> Retained<NSImageSymbolConfiguration> {
    NSImageSymbolConfiguration::configurationWithPointSize_weight(points, constant!(objc2_app_kit::NSFontWeightRegular))
}

/// Changes the fixed width and height `view` was given to `width` and `height`; `None` leaves a side as it is.
pub fn resize(view: &NSView, width: Option<f64>, height: Option<f64>) {
    for constraint in view.constraints() {
        // Intrinsic sizes are constraints of a private subclass, which must not be changed.
        let own = constraint.class() == NSLayoutConstraint::class()
            && constraint.secondAttribute() == NSLayoutAttribute::NotAnAttribute
            && constraint.relation() == NSLayoutRelation::Equal;
        let side = match constraint.firstAttribute() {
            NSLayoutAttribute::Width => width,
            NSLayoutAttribute::Height => height,
            _ => None,
        };
        if let Some(side) = side.filter(|_| own) {
            constraint.setConstant(side);
        }
    }
}

/// A borderless button in the accent colour, read as a link.
pub fn link(mtm: MainThreadMarker, title: &str, target: &AnyObject, action: Sel, tag: isize) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, target, action);
    button.setTag(tag);
    button.setBordered(false);
    button.setFont(Some(&super::style::chat_small()));
    button.setContentTintColor(Some(&paint::link()));
    button
}

/// A borderless symbol button.
pub fn symbol_button(
    mtm: MainThreadMarker,
    name: &str,
    description: &str,
    points: f64,
    target: &AnyObject,
    action: Sel,
    tag: isize,
) -> Retained<NSButton> {
    let button = ide_ui_common::util::symbol_button(mtm, name, description, points, Some(target), action);
    crate::noted::note_symbol(&button, points / chat(1.0));
    button.setTag(tag);
    button.setContentTintColor(Some(&paint::text_muted()));
    button
}

/// A small spinning progress indicator, already turning.
pub fn spinner(mtm: MainThreadMarker) -> Retained<NSProgressIndicator> {
    let spinner = NSProgressIndicator::new(mtm);
    spinner.setStyle(NSProgressIndicatorStyle::Spinning);
    let side = crate::style::chat(12.0);
    spinner.setControlSize(spinner_size());
    spinner.setIndeterminate(true);
    spinner.setDisplayedWhenStopped(false);
    spinner.setTranslatesAutoresizingMaskIntoConstraints(false);
    fixed_size(&spinner, side, side);
    // SAFETY: The indicator is on the main thread, where it animates.
    unsafe { spinner.startAnimation(None) };
    spinner
}

/// The control size a spinner needs at the text size of now: a small one draws 16 points at most.
pub(crate) fn spinner_size() -> NSControlSize {
    if chat(12.0) > 16.0 {
        NSControlSize::Regular
    } else {
        NSControlSize::Small
    }
}

/// Makes `view` one element for VoiceOver, read as `summary`.
pub fn group(view: &NSView, summary: &str) {
    view.setAccessibilityElement(true);
    view.setAccessibilityRole(Some(constant!(NSAccessibilityGroupRole)));
    view.setAccessibilityLabel(Some(&ns(summary)));
}

pub fn fixed_width(view: &NSView, width: f64) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.widthAnchor().constraintEqualToConstant(width).setActive(true);
}

pub fn fixed_height(view: &NSView, height: f64) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.heightAnchor().constraintEqualToConstant(height).setActive(true);
}

/// Has `view` keep its own width in a row rather than stretch.
pub fn hug(view: &NSView) {
    view.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    view.setContentCompressionResistancePriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
}

pub fn view(view: &NSView) -> Retained<NSView> {
    view.retain()
}
