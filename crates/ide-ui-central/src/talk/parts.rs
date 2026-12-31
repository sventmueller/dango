//! The pieces the entries of the conversation are drawn with.

use ide_ui_agent_kit::{markdown, style, ui};
use ide_ui_common::util::{activate, ns, set_label, symbol};
use ide_ui_common::{build, paint};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSAccessibility, NSAttributedStringNSStringDrawing, NSButton, NSColor, NSControlSize, NSFont,
    NSLayoutConstraintOrientation, NSLineBreakMode, NSStackView, NSTextField, NSView,
};
use objc2_foundation::NSAttributedString;
use splat_i18n::{t, tf};

use ide_ui_agent_cards::text::CardText;

/// The corners of a card.
pub(crate) const RADIUS: f64 = 10.0;
/// The corners of what the user said.
const BUBBLE: f64 = 14.0;
/// How much of the column's width the user's words keep free at its leading edge, as a share.
const FREE: f64 = 0.2;

/// A push button of a card, which VoiceOver reads with what it is `about`.
pub(crate) fn push(
    mtm: MainThreadMarker,
    title: &str,
    about: &str,
    (target, action): (&AnyObject, Sel),
    tag: isize,
) -> Retained<NSButton> {
    let button = build::push_button(mtm, title, target, action);
    button.setTag(tag);
    ui::size_control(&button, NSControlSize::Regular);
    if !about.is_empty() {
        set_label(&button, Some(&tf("{}: {}", &[title, about])));
    }
    ui::hug(&button);
    button
}

/// `text`, which wraps at the width it is given.
pub(crate) fn wrapping(mtm: MainThreadMarker, text: &str, font: &NSFont, color: &NSColor) -> Retained<NSTextField> {
    let field = ui::wrapping(mtm, text, font, color, 200.0);
    ui::wrap_at_own_width(&field);
    field
}

/// `field` with a symbol before its first line.
pub(crate) fn with_symbol(
    mtm: MainThreadMarker,
    (name, tint): (&str, &NSColor),
    field: &NSView,
) -> Retained<NSStackView> {
    let icon = ui::icon(mtm, name, "", style::chat(style::SMALL), tint);
    icon.setImage(symbol(name, "").as_deref());
    icon.setAccessibilityElement(false);
    ui::fixed_width(&icon, style::chat(16.0));
    let row = ui::row(mtm, 6.0, &[&icon, field]);
    row.setAlignment(objc2_app_kit::NSLayoutAttribute::FirstBaseline);
    row
}

/// `content` in the rounded frame of a card.
pub(crate) fn card(mtm: MainThreadMarker, content: &NSView) -> Retained<NSView> {
    let insets = ui::insets(10.0, 12.0, 10.0, 12.0);
    let frame = ui::framed(mtm, content, &paint::border(), Some(&paint::raised()), RADIUS, insets);
    Retained::into_super(frame)
}

/// The words of the user, as wide as they are, at the trailing edge.
pub(crate) fn bubble(mtm: MainThreadMarker, words: &str) -> Retained<NSView> {
    let words = markdown::plain(words, &style::chat_body(), &paint::text());
    let natural = width_of(&words);
    let text = CardText::new(mtm, &words, natural, true);
    let insets = ui::insets(8.0, 12.0, 8.0, 12.0);
    let clear = NSColor::clearColor();
    let frame = ui::framed(mtm, &text, &clear, Some(&paint::fill()), BUBBLE, insets);
    let wanted = text.widthAnchor().constraintEqualToConstant(natural);
    wanted.setPriority(700.0);
    let holder = trailing(mtm, &frame);
    activate([wanted]);
    holder
}

/// A file the user attached, by its name and size, at the trailing edge; a click has `target` do `action`.
pub(crate) fn file(
    mtm: MainThreadMarker,
    (name, size): (&str, String),
    (target, action): (&AnyObject, Sel),
    tag: isize,
) -> Retained<NSView> {
    let icon = ui::icon(mtm, "paperclip", "", style::chat(style::SMALL), &paint::icon_muted());
    icon.setAccessibilityElement(false);
    let link = ui::link(mtm, name, target, action, tag);
    link.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    link.setToolTip(Some(&ns(name)));
    link.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
    set_label(&link, Some(&tf("{}: {}", &[t("Datei öffnen"), name])));
    let size = ui::label(mtm, &size, &style::chat_small(), &paint::text_muted());
    ui::hug(&size);
    let row = ui::row(mtm, 6.0, &[&icon, &link, &size]);
    trailing(
        mtm,
        &ui::framed(mtm, &row, &paint::border(), None, 6.0, ui::insets(4.0, 8.0, 4.0, 8.0)),
    )
}

/// `frame` at the trailing edge of a view that leaves some of its width free before it.
fn trailing(mtm: MainThreadMarker, frame: &NSView) -> Retained<NSView> {
    let holder = NSView::new(mtm);
    holder.addSubview(frame);
    frame.setTranslatesAutoresizingMaskIntoConstraints(false);
    let most = frame
        .widthAnchor()
        .constraintLessThanOrEqualToAnchor_multiplier(&holder.widthAnchor(), 1.0 - FREE);
    activate([
        most,
        frame.trailingAnchor().constraintEqualToAnchor(&holder.trailingAnchor()),
        frame.topAnchor().constraintEqualToAnchor(&holder.topAnchor()),
        frame.bottomAnchor().constraintEqualToAnchor(&holder.bottomAnchor()),
    ]);
    holder
}

/// How wide `text` is without a break.
fn width_of(text: &NSAttributedString) -> f64 {
    text.size().width.ceil() + 1.0
}
